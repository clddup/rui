// Linked ONLY to the isolated R6 executable. Only the atomics cross threads.
#import <AppKit/AppKit.h>
#import <Metal/Metal.h>
#import <QuartzCore/QuartzCore.h>
#include <stdatomic.h>
#include <unistd.h>

static _Atomic unsigned completed;
static _Atomic double lastPresented;
static _Atomic int invalid;
static unsigned pending, rendered, drawing, attached;
static double start, entered, posted;
static double building, built;
static int64_t marker;
static NSEvent *routed;

unsigned r6_completed(void) { return atomic_load(&completed); }
int r6_invalid(void) { return atomic_load(&invalid); }

// Do not activate other applications, warp the cursor or request TCC permissions.
int r6_desktop(void) {
    @autoreleasepool {
        NSDictionary *s = CFBridgingRelease(CGSessionCopyCurrentDictionary());
        return [s[@"kCGSSessionOnConsoleKey"] boolValue] &&
            ![s[@"CGSSessionScreenIsLocked"] boolValue];
    }
}

static NSWindow *target(void) {
    NSWindow *w = NSApp.keyWindow;
    if (!NSApp.isActive || !w || !(w.occlusionState & NSWindowOcclusionStateVisible))
        return nil;
    return r6_desktop() ? w : nil;
}
int r6_active(void) {
    return target().isKeyWindow;
}

int r6_post(unsigned serial) {
    NSWindow *w = target();
    if (!w || !CGPreflightPostEventAccess()) return 0;
    if (!marker) {
        marker = ((int64_t)arc4random() + 1) << 8;
        // PostToPid delivers a windowless event on some macOS versions. Route only
        // our own marked event to our key window, retaining its original OS timestamp.
        [NSEvent addLocalMonitorForEventsMatchingMask:NSEventMaskLeftMouseDown | NSEventMaskLeftMouseUp
            handler:^NSEvent *(NSEvent *ev) {
                if (!ev.CGEvent) return ev;
                int64_t tag = CGEventGetIntegerValueField(ev.CGEvent, kCGEventSourceUserData);
                if (tag <= marker || tag > marker + 90) return ev;
                int64_t seq = tag - marker;
                NSWindow *own = target();
                if (!own || CGEventGetIntegerValueField(ev.CGEvent, kCGEventSourceUnixProcessID) != getpid()
                    || fabs(ev.timestamp - CGEventGetTimestamp(ev.CGEvent) * 1e-9) > 0.001) {
                    atomic_store(&invalid, 1);
                    return nil;
                }
                NSRect rect = own.contentView.frame;
                NSEvent *addressed = [NSEvent mouseEventWithType:ev.type
                    location:NSMakePoint(NSMidX(rect), NSMidY(rect)) modifierFlags:0
                    timestamp:ev.timestamp windowNumber:own.windowNumber context:nil
                    eventNumber:seq clickCount:1 pressure:0.0];
                if (ev.type == NSEventTypeLeftMouseDown) routed = addressed;
                [NSApp postEvent:addressed atStart:NO];
                return nil;
            }];
    }
    NSRect b = w.frame;
    CGPoint pos = CGPointMake(NSMidX(b), NSMaxY(NSScreen.screens.firstObject.frame) - NSMidY(b));
    posted = CACurrentMediaTime();
    for (int i = 0; i < 2; ++i) {
        CGEventRef ev = CGEventCreateMouseEvent(NULL, i ? kCGEventLeftMouseUp :
                              kCGEventLeftMouseDown, pos, kCGMouseButtonLeft);
        if (!ev) return 0;
        CGEventSetIntegerValueField(ev, kCGEventSourceUserData, marker + serial);
        CGEventSetIntegerValueField(ev, kCGMouseEventWindowUnderMousePointer, w.windowNumber);
        CGEventSetIntegerValueField(ev, kCGMouseEventWindowUnderMousePointerThatCanHandleThisEvent,
                                    w.windowNumber);
        CGEventPostToPid(getpid(), ev);
        CFRelease(ev);
    }
    return 1;
}

int r6_begin(unsigned serial, int injected, int press) {
    double now = CACurrentMediaTime();
    NSEvent *ev = NSApp.currentEvent;
    // GPUI can issue hover updates without a mouse NSEvent during activation or redraw.
    // Do not admit those as physical inputs or advance the business sequence.
    NSEventType expected = press ? NSEventTypeLeftMouseDown : NSEventTypeMouseMoved;
    if (!injected && (!ev || ev.type != expected || ev.window != NSApp.keyWindow ||
        !ev.CGEvent || ev.timestamp <= 0 ||
        CGEventGetIntegerValueField(ev.CGEvent, kCGEventSourceUserData) != 0 ||
        CGEventGetIntegerValueField(ev.CGEvent, kCGEventSourceUnixProcessID) == getpid()))
        return -1;
    if (!ev || ev.window != NSApp.keyWindow || !NSApp.isActive) return -2;
    if (ev.type != expected) return -3;
    if (ev.timestamp <= 0 || ev.timestamp > now) {
        printf("invalid=event-time event=%.9f now=%.9f\n", ev.timestamp, now);
        return 0;
    }
    if (injected) {
        if (!routed || fabs(ev.timestamp - routed.timestamp) > 0.000001 || ev.eventNumber != serial || ev.timestamp + 0.00001 < posted) return 0;
        routed = nil;
    } else {
        // A missing marker is not proof of physical origin. Manual runs need a witness.
        double cg = CGEventGetTimestamp(ev.CGEvent) * 1e-9;
        if (fabs(ev.timestamp - cg) > 0.001) {
            printf("invalid=cg-time event=%.9f cg=%.9f\n", ev.timestamp, cg);
            return 0;
        }
        if (ev.timestamp <= atomic_load(&lastPresented)) return -1;
    }
    start = ev.timestamp;
    entered = now;
    building = built = 0;
    pending = serial;
    return 1;
}

// These timestamps belong to the first root construction of the tagged value,
// not unrelated hover/focus redraws or a later paint of the same view.
void r6_build_started(void) {
    if (pending > attached && !built) building = CACurrentMediaTime();
}

void r6_built(unsigned serial) {
    if (serial == pending && serial > attached && !built) built = CACurrentMediaTime();
}

void r6_render(unsigned serial) {
    if (!serial || serial <= attached) return;
    if (serial != pending || rendered != 0) atomic_store(&invalid, 1);
    rendered = serial;
}

void r6_prepare(void) {
    if (drawing) atomic_store(&invalid, 1); // A previous tagged draw failed before submission.
    drawing = rendered;
    rendered = 0;
}

void r6_drawable(id<MTLDrawable> drawable) {
    if (!drawing) return;
    if (drawing != pending || pending != attached + 1) {
        atomic_store(&invalid, 1);
        return;
    }
    drawing = 0;
    unsigned serial = attached = pending;
    double a = start, b = entered, c = CACurrentMediaTime();
    double root = building, ready = built;
    [drawable addPresentedHandler:^(id<MTLDrawable> item) {
        double d = item.presentedTime, e = CACurrentMediaTime();
        if (!(atomic_load(&lastPresented) < a && a <= b && b <= root && root <= ready &&
              ready <= c && c < d && d <= e))
            atomic_store(&invalid, 1);
        printf("frame=%u event=%.9f handler=%.9f root=%.9f built=%.9f hook=%.9f presented=%.9f callback=%.9f\n",
               serial, a, b, root, ready, c, d, e);
        fflush(stdout);
        atomic_store(&lastPresented, d);
        atomic_store(&completed, serial);
    }];
}

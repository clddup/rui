// macOS Release instrumentation for a disposable, single-window app only.
#import <AppKit/AppKit.h>
#import <Metal/Metal.h>
#import <QuartzCore/QuartzCore.h>
#include <libproc.h>
#include <sys/resource.h>
#include <unistd.h>

static double started, submitted;
static unsigned roots, draws, gpuiDraws, presentOnly;
static double cpuBefore;
static double sampled;
static NSWindow *observed;
static NSString *invalid;
static BOOL keyAtPresentation;

void app_started(void) { started = CACurrentMediaTime(); }
void app_root(void) { roots++; }
void app_draw(void) { gpuiDraws++; }
void app_represent(void) { presentOnly++; }
void r6_prepare(void) { draws++; }

static BOOL visible(void) {
    return NSApp.isActive && observed.isKeyWindow &&
        (observed.occlusionState & NSWindowOcclusionStateVisible);
}

static double cpuSeconds(void) {
    struct rusage info;
    if (getrusage(RUSAGE_SELF, &info)) exit(3);
    return info.ru_utime.tv_sec + info.ru_stime.tv_sec +
        (info.ru_utime.tv_usec + info.ru_stime.tv_usec) / 1e6;
}

static void sample(double first, int tick) {
    if (!visible() || invalid) {
        fprintf(stderr, "invalid=%s tick=%d active=%d key=%d visible=%d\n",
                (invalid ?: @"window-unavailable").UTF8String, tick, NSApp.isActive,
                observed.isKeyWindow, !!(observed.occlusionState & NSWindowOcclusionStateVisible));
        exit(2);
    }
    if (tick == 0) {
        for (NSString *name in @[NSWindowDidResignKeyNotification,
                                 NSWindowDidChangeOcclusionStateNotification,
                                 NSWindowDidChangeBackingPropertiesNotification]) {
            [NSNotificationCenter.defaultCenter addObserverForName:name object:observed
                queue:NSOperationQueue.mainQueue usingBlock:^(NSNotification *note) {
                    if (!invalid) invalid = note.name;
                }];
        }
        [NSEvent addLocalMonitorForEventsMatchingMask:
            NSEventMaskMouseMoved | NSEventMaskLeftMouseDown | NSEventMaskRightMouseDown |
            NSEventMaskScrollWheel | NSEventMaskKeyDown | NSEventMaskLeftMouseDragged
            handler:^NSEvent *(NSEvent *event) {
                if (event.window == observed && !invalid) invalid = @"input";
                return event;
            }];
        cpuBefore = cpuSeconds();
        sampled = CACurrentMediaTime();
        roots = draws = gpuiDraws = presentOnly = 0;
    }
    if (tick == 3) {
        struct rusage_info_v4 after;
        if (proc_pid_rusage(getpid(), RUSAGE_INFO_V4, (rusage_info_t *)&after)) exit(3);
        double duration = CACurrentMediaTime() - sampled;
        double cpu = cpuSeconds() - cpuBefore;
        printf("first_ms=%.4f submit_ms=%.4f seconds=%.4f cpu_pct=%.4f footprint_mb=%.4f "
               "roots=%u draws=%u gpui_draws=%u present_only=%u scale=%.2f first_key=%d\n",
               (first - started) * 1000, (submitted - started) * 1000, duration,
               cpu * 100 / duration, after.ri_phys_footprint / 1e6, roots, draws,
               gpuiDraws, presentOnly, observed.backingScaleFactor, keyAtPresentation);
        fflush(stdout);
        exit(0);
    }
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, NSEC_PER_SEC), dispatch_get_main_queue(), ^{
        sample(first, tick + 1);
    });
}

void r6_drawable(id<MTLDrawable> drawable) {
    if (!roots || submitted) return;
    double hook = CACurrentMediaTime();
    [drawable addPresentedHandler:^(id<MTLDrawable> item) {
        double first = item.presentedTime;
        dispatch_async(dispatch_get_main_queue(), ^{
            if (submitted || first == 0) return; // A discarded drawable is not a presentation.
            if (!(started > 0 && started < hook && hook < first &&
                  first <= CACurrentMediaTime())) {
                fprintf(stderr, "invalid=timing main=%f hook=%f first=%f\n", started, hook, first);
                exit(2);
            }
            submitted = hook;
            // First presentation can precede AppKit's activation notification.
            // Report that fact; require continuous key status for CPU sampling.
            keyAtPresentation = NSApp.isActive && NSApp.keyWindow.isKeyWindow;
            // Exclude launch activity before observing three seconds of steady use.
            dispatch_after(dispatch_time(DISPATCH_TIME_NOW, NSEC_PER_SEC), dispatch_get_main_queue(), ^{
                observed = NSApp.keyWindow;
                sample(first, 0);
            });
        });
    }];
}

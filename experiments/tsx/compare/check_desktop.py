import sys
from pathlib import Path

def check(out):
    events=(out/"events.log").read_text().splitlines()
    assert any(l.startswith("complete,") and "second_released=true" in l for l in events)
    rows=[l.split(",") for l in events if l.startswith("sample,")]
    for i in ("0","1"):
        series=[r for r in rows if r[2]==i]
        assert any(r[3]=="true" for r in series)
        assert all(int(r[8])==0 and int(r[13])<=15 for r in series)
        r=series[-1]
        assert int(r[4])>int(r[5])*5 and int(r[5])>int(r[6])*3
        assert int(r[20])>0
        if "cache=true" in events[0]:
            assert int(r[17])>int(r[16]) and int(r[9])<int(r[17])//2
        else:
            assert int(r[17])==int(r[16])==int(r[9])
        print(i,r)
    assert max(int(r[12]) for r in rows)==100000
    print("PASS visible, virtualized, coalesced, no script errors, window 2 released")
if __name__=="__main__":
    check(Path(sys.argv[1]))

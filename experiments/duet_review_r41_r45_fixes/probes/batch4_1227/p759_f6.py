import sys
mode, ms = sys.argv[1], sys.argv[2]
p='tests/test_intake.cpp'; s=open(p).read()
old='''    u64 ok = 0;
    const auto fill_by'''
assert old in s
s=s.replace(old,'''    for (u16 q = 0; q < kN; ++q) if (q != kD) Engine::debug_hold_wal(q, true);  // PROBE: a slow flush on every sender
    std::thread probe_release([&] { std::this_thread::sleep_for(std::chrono::milliseconds(%s)); for (u16 q = 0; q < kN; ++q) if (q != kD) Engine::debug_hold_wal(q, false); });
    u64 ok = 0;
    const auto fill_by''' % ms)
old2='    if (eng.stats(kD).followups_gated == 0) std::_Exit(4);'
s=s.replace(old2,'    probe_release.join();\n'+old2)
if mode=='old':
    s=s.replace('} else if (s != kD && eng.stats(kD).followups_gated == 0','} else if (false && s != kD && eng.stats(kD).followups_gated == 0')
if '#include <thread>' not in s: s='#include <thread>\n'+s
open(p,'w').write(s)

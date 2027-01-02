#!/usr/bin/env python3
"""The checker is tested first (docs/RUST_DEFAULT_PLAN.md 3.1): a good run with takeovers, moves, repeats, lost answers
and a slot that comes back passes; the same run with one thing wrong in it does not, and for the reason named."""
import contextlib
import copy
import io
import json
import os
import random
import sys
import tempfile

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import check  # noqa: E402
import load  # noqa: E402
from check import BASE  # noqa: E402

SLOT = {"a": 1, "b": 1, "c": 2, "d": 2, "e": 2}  # "e" has deposits only


def good(seed):
    """A run as a correct cluster gives it, and for each operation whether it ran."""
    r, t, log, ran = random.Random(seed), 0, [], {}
    balance = {a: 2**61 for a in SLOT}
    version, place = {a: 1 for a in SLOT}, {1: [0, 1], 2: [1, 1]}  # a slot's group and arrival
    primary, term, epoch, n = [1, 3], [1, 1], 1, 0

    def now():
        nonlocal t
        t += r.randint(1, 9)
        return t

    def served(a):
        group, arrived = place[SLOT[a]]
        log.append(["served", now(), now(), a, SLOT[a], group, primary[group], term[group], arrived, version[a]])

    for a in SLOT:
        log.append(["read", now(), now(), a, balance[a], version[a]])
    for _ in range(6):
        for exponent in r.sample(range(10), 9):
            n += 1
            two = r.sample("abcd", 2)
            if r.random() < 0.2:
                two[0] = "e"
            amounts = {two[0]: BASE**exponent} if two[0] == "e" or r.random() < 0.4 else {two[0]: -(BASE**exponent), two[1]: BASE**exponent}
            op = f"op{n}"
            sent = now()
            log.append(["send", sent, op, amounts])
            what = r.choice(["done", "done", "done", "refused", "unknown", "silent", "repeated"])
            ran[op] = what in ("done", "repeated") or what != "refused" and r.random() < 0.5
            if ran[op]:
                for a, x in amounts.items():
                    balance[a], version[a] = balance[a] + x, version[a] + 1
            if what == "repeated":
                log.append(["said", sent, now(), op, "unknown", {}])
                log.append(["send", now(), op, amounts])
                what = "done"
            if what != "silent":
                log.append(["said", sent, now(), op, what, {two[0]: version[two[0]]} if what == "done" else {}])
            served(r.choice(sorted(SLOT)))
            kind = r.random()
            if kind < 0.1:
                g = r.randrange(2)
                primary[g], term[g] = primary[g] + (1 if primary[g] % 2 else -1), term[g] + 1
                log.append(["reached", now(), "takeovers"])
            elif kind < 0.2:
                slot, epoch = r.choice([1, 2]), epoch + 1
                place[slot] = [1 - place[slot][0], epoch]
                log.append(["owner", now(), epoch, slot, place[slot][0]])
                log.append(["reached", now(), "moves"])
        for a in SLOT:
            log.append(["read", now(), now(), a, balance[a], version[a]])
    return log, ran


def verdict(log, need=None):
    """Of the log cut in two files, as two clients write it."""
    with tempfile.TemporaryDirectory(prefix="snc-check-") as d:
        for i in range(2):
            with open(f"{d}/{i}", "w") as f:
                mine = [e for e in log if (e[0] in ("served", "owner", "reached")) == bool(i)]
                f.writelines(json.dumps(e) + "\n" for e in mine)
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            rc = check.check([f"{d}/0", f"{d}/1"], need or {})
    return rc, out.getvalue()


def expect(what, log, rc, why, need=None):
    got, out = verdict(log, need)
    assert got == rc and why in out, f"{what}: {got}, not {rc} with '{why}':\n{out}"


def last(log, kind, **at):
    return max(i for i, e in enumerate(log) if e[0] == kind and all(e[int(k[1:])] == v for k, v in at.items()))


def changed(log, op, log_ran, by):
    """The log of a run in which that operation ran `by` times more on each of its accounts."""
    log = copy.deepcopy(log)
    amounts = next(e[3] for e in log if e[0] == "send" and e[2] == op)
    at = next(i for i, e in enumerate(log) if e[0] == "send" and e[2] == op)
    for e in log[at:]:
        if e[0] == "read" and e[3] in amounts:
            e[4], e[5] = e[4] + by * amounts[e[3]], e[5] + by
        if e[0] == "served" and e[3] in amounts:
            e[9] += by
        if e[0] == "said":
            e[5] = {a: v + by * (a in amounts) for a, v in e[5].items()}
    return log


def carried(times):
    """Transfers of 1 and of BASE, of which the first ran BASE + 1 times and the second never: the balances are right."""
    a, b, v = 2**60, 2**60, BASE + 2
    sent = [e for op, x in (("one", 1), ("other", BASE)) for e in (["send", 3, op, {"a": -x, "b": x}], ["said", 3, 4, op, "done", {}])]
    return [["read", 1, 2, "a", a, 1], ["read", 1, 2, "b", b, 1], *sent,
            ["read", 5, 6, "a", a - 1 - BASE, 1 + times * (v - 1)], ["read", 5, 6, "b", b + 1 + BASE, v]]


def thrown_away():
    """What a worker logs of an operation whose first answer it throws away, when the repeat finds its session gone."""
    w, log, said = load.Worker.__new__(load.Worker), [], [("OK", False, 2), ("E_SESSION_EXPIRED", False, 0)]

    class Group:
        def call(self, *_):
            return said.pop(0)

        def other(self):
            pass

    class Always(random.Random):
        def random(self):
            return 0.0

    account = bytes(16)
    w.r, w.log, w.shards, w.groups, w.owner = Always(), lambda *e: log.append(list(e)), 1, [Group()], {load.slot_of(account): 0}
    w.sessions, w.total, w.doubt, w.stats = {(0, 0): [bytes(16), 0]}, 0, False, {}
    w.run("op", account, None, 1)
    return [["read", 1, 2, account.hex(), 100, 1], *log, ["read", load.now(), load.now(), account.hex(), 100, 1]]


def main():
    expect("a lost one whose first answer was thrown away", thrown_away(), 1, "operation op (done) ran 0 times")
    for times in (1, 2):
        expect("one that ran as often as two", carried(times), 2, f"run {BASE} times more")
    for seed in range(200):
        log, ran = good(seed)
        rc, out = verdict(log)
        assert rc == 0, f"good run {seed}:\n{out}"
        said = {e[3]: e[4] for e in log if e[0] == "said"}
        r = random.Random(seed)
        done, refused = (r.choice([op for op, w in said.items() if w == x]) for x in ("done", "refused"))
        unknown = next((op for op in ran if said.get(op, "unknown") == "unknown" and ran[op]), None)
        expect("one taken out", changed(log, done, ran, -1), 1, f"operation {done} (done) ran 0 times")
        expect("one doubled", changed(log, done, ran, 1), 1, f"operation {done} (done) ran 2 times")
        expect("a refused one ran", changed(log, refused, ran, 1), 1, f"operation {refused} (refused) ran 1 times")
        if unknown:
            expect("an unknown one doubled", changed(log, unknown, ran, 1), 1, f"operation {unknown} (unknown) ran 2 times")
            assert verdict(changed(log, unknown, ran, -1))[0] == 0, "an unknown one may have run or not"

        # Two equal amounts, one lost and one doubled: no balance can tell.
        i = next(i for i, e in enumerate(log) if e[0] == "send" and len(e[3]) == 1)
        twin = copy.deepcopy(log[i])
        twin[2] = "twin"
        expect("two of one amount", log[:i + 1] + [twin] + log[i + 1:], 2, "have the same amount")
        expect("not a power", log[:i] + [["send", log[i][1], "odd", {"a": 2}]] + log[i:], 2, "is no power of")

        # Only one side of a transfer.
        pair = next((e for e in log if e[0] == "send" and len(e[3]) == 2 and said.get(e[2], "unknown") == "unknown" and
                     ran[e[2]]), None)
        if pair:
            half = copy.deepcopy(log)
            b = list(pair[3])[1]
            for e in half[half.index(pair):]:
                if e[0] == "read" and e[3] == b:
                    e[4], e[5] = e[4] - pair[3][b], e[5] - 1
                if e[0] == "served" and e[3] == b:
                    e[9] -= 1
                if e[0] == "said" and b in e[5]:
                    e[5][b] -= 1
            expect("half a transfer", half, 1, f"operation {pair[2]} ran {{")

        # Money from nowhere, and a version that says more than the balance.
        end = last(log, "read")
        more = copy.deepcopy(log)
        more[end][4] += BASE**10
        expect("from nowhere", more, 1, "is from no operation")
        for a, by in (("e", 1), ("e", -1), ("a", -1)):
            more = copy.deepcopy(log)
            for e in more[last(log, "read", _3=a):][:1]:
                e[5] += by
            expect("a version that is not the count", more, 1, "version")

        # Who serves. The last one that did answers once more, and then somebody who must not.
        t = log[-1][2]
        s = copy.deepcopy(log[last(log, "served")])
        s[1:3] = [t + 1, t + 2]
        reads = {e[3]: e[5] for e in log if e[0] == "read"}
        s[9] = reads[s[3]]
        group, node, term, epoch = s[5:9]
        peer, other = node + (1 if node % 2 else -1), 1 - group

        def then(sent, group=group, node=node, term=term, epoch=epoch, version=s[9]):
            return log + [s, ["served", t + sent, t + 20, *s[3:5], group, node, term, epoch, version]]

        assert verdict(then(3))[0] == 0
        expect("both of a pair, one term", then(3, node=peer), 1, "both served it")
        expect("the older primary", log + [s[:7] + [term + 1] + s[8:]] + then(3, node=peer)[-1:], 1,
               "served a request sent after")
        assert verdict(log + [s[:7] + [term + 1] + s[8:]] + then(1)[-1:])[0] == 0, "sent before that answer"
        expect("an older value", then(3, version=s[9] - 1), 1, f"answered version {s[9] - 1} to a request sent after")
        # The slot moves on; its old group answers with the same value and in the same term.
        moved = log + [s, ["owner", t + 3, epoch + 50, s[4], other]]
        new = ["served", t + 4, t + 5, *s[3:5], other, 2 * other + 1, 1, epoch + 50, s[9]]
        old = ["served", t + 6, t + 7, *s[3:5], group, node, term, epoch, s[9]]
        assert verdict([*moved, new])[0] == 0
        expect("the old group serves on", [*moved, new, old], 1, "served a request sent after")
        expect("the old group at the new epoch", [*moved, old[:8] + [epoch + 50] + old[9:]], 1, "at that epoch it is")
        expect("both groups at one epoch", [*log, s, new[:8] + [epoch] + new[9:]], 1, "at that epoch it is")
        back = [["owner", t + 8, epoch + 51, s[4], group], ["served", t + 9, t + 10, *s[3:8], epoch + 51, s[9]]]
        assert verdict([*moved, new, *back])[0] == 0, "a slot that moved away and properly came back"

        # Nothing to judge, or too little.
        expect("no progress", log, 2, "takeovers, fewer than 99", {"takeovers": 99})
        expect("an open batch", log[:last(log, "send") + 1], 2, "without a read after them")
        expect("nothing", [], 2, "0 operations, fewer than 1")
    print("test_check: 200 good runs pass, and 23 kinds of wrong ones are named")


if __name__ == "__main__":
    main()

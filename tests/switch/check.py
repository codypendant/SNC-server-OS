#!/usr/bin/env python3
"""The checker of docs/RUST_DEFAULT_PLAN.md 3.1: judges the logs that a run's clients wrote, and nothing else.

A log is one JSON list a line, in the order of the line's last time (ns of one clock):

  ["read",   sent, answered, account, balance, version]       while no operation of the account is open: ends a batch of
                                                              them, and the next one starts from it
  ["send",   t, op, {account: amount, ...}]                   a deposit has one account, a transfer two; the same op again
                                                              is a repeat of the same number
  ["said",   sent, answered, op, "done"|"refused"|"unknown", {account: version}]
  ["served", sent, answered, account, slot, group, node, term, epoch, version]
                                                              an OK of that node, in its term and at the slot's arrival
  ["seen",   sent, answered, account, version]                an OK of somebody
  ["owner",  t, epoch, slot, group]                           what the placement says
  ["reached", t, WHAT]                                        a takeover, a finished move, a fault: progress

An amount is a power of BASE that no other operation of the account's batch has, so each digit of the balance to that base
says how often that operation ran. An operation that ran BASE times or more would look like another one; but each run raises
the version, so if that rose by less, none did. The version says how many ran in all, but for an account that had transfers:
their receipts raise it too, and a repeated one does so again (AFR-G-57: by one for each record), so there it is an upper
bound.

Ends with "passed", "FAILED" and why, or "not decided" and why (exit 0, 1, 2).
Usage: check.py [--need WHAT=N,...] LOG...
"""
import bisect
import heapq
import json
import sys
from collections import Counter

BASE = 64
LATE = 120 * 10**9  # no request of a client is open for as long


class Highest:
    """What had been answered by a time: the highest value, and who said it."""

    def __init__(self):
        self.at, self.top = [], []

    def before(self, t):
        i = bisect.bisect_left(self.at, t)
        return self.top[i - 1] if i else None

    def add(self, t, value, who):
        if self.top and self.top[-1][0] >= value:
            return
        self.at.append(t)
        self.top.append((value, who))
        if len(self.at) > 64 and self.at[32] < t - LATE:
            del self.at[:31], self.top[:31]


class Checker:
    def __init__(self):
        self.failed, self.undecided, self.count = [], [], Counter()
        self.start = {}    # account -> (balance, version) at the start of its batch
        self.batch = {}    # account -> {exponent: op}
        self.ops = {}      # op -> [amounts, said, {account: times}]
        self.transfers = set()
        self.versions, self.places, self.owners = {}, {}, {}

    def fail(self, why):
        self.failed.append(why)

    def event(self, kind, *e):
        getattr(self, kind)(*e)

    def reached(self, _, what):
        self.count[what] += 1

    def version(self, sent, answered, account, version, who):
        seen = self.versions.setdefault(account, Highest())
        high = seen.before(sent)
        if high and high[0] > version:
            self.fail(f"account {account}: {who} answered version {version} to a request sent after {high[1]} had "
                      f"answered {high[0]}")
        seen.add(answered, version, who)

    def send(self, _, op, amounts):
        if op in self.ops:
            if self.ops[op][0] != amounts:
                self.undecided.append(f"operation {op} was sent with other amounts")
            return
        self.ops[op] = [amounts, "unknown", {}]
        self.transfers.update(amounts if len(amounts) > 1 else ())
        for account, amount in amounts.items():
            exponent = (abs(amount).bit_length() - 1) // (BASE.bit_length() - 1)
            if abs(amount) != BASE**exponent:
                self.undecided.append(f"operation {op}: {amount} is no power of {BASE}")
            elif account not in self.start:
                self.undecided.append(f"account {account} has operations before its first read")
            elif (other := self.batch[account].setdefault(exponent, op)) != op:
                self.undecided.append(f"account {account}: operations {other} and {op} have the same amount")

    def said(self, sent, answered, op, what, versions):
        for account, version in versions.items():
            self.version(sent, answered, account, version, f"operation {op}")
        if op not in self.ops:
            return self.undecided.append(f"an answer to operation {op}, which was never sent")
        o = self.ops[op]
        if {what, o[1]} == {"done", "refused"}:
            self.fail(f"operation {op} was both done and refused")
        if what != "unknown":
            o[1] = what
        self.count["answers"] += 1

    def read(self, sent, answered, account, balance, version):
        self.version(sent, answered, account, version, "a read")
        if account in self.start:
            self.judge(account, balance, version)
        self.start[account], self.batch[account] = (balance, version), {}

    def judge(self, account, balance, version):
        before = self.start[account]
        rest, ran = balance - before[0], 0
        for exponent, op in sorted(self.batch[account].items()):
            amounts, said, times = self.ops[op]
            sign = 1 if amounts[account] > 0 else -1
            n = sign * rest // BASE**exponent % BASE if rest % BASE**exponent == 0 else None
            if n is None:
                break
            rest -= sign * n * BASE**exponent
            ran, times[account] = ran + n, n
            if n > 1 or (said == "done" and n != 1) or (said == "refused" and n != 0):
                self.fail(f"account {account}: operation {op} ({said}) ran {n} times")
            if len(times) == len(amounts):
                if len(set(times.values())) > 1:
                    self.fail(f"operation {op} ran {times} times")
                self.count["operations"] += 1
                self.count["unknown"] += said == "unknown"
                del self.ops[op]
        if rest:
            self.fail(f"account {account}: its balance went from {before[0]} to {balance}, and {rest} is from no "
                      "operation")
        elif (more := version - before[1] - ran) < 0 or more and account not in self.transfers:
            self.fail(f"account {account}: {ran} operations ran, and its version went from {before[1]} to {version}")
        elif more >= BASE - 1:
            self.undecided.append(f"account {account}: its version rose by {more} more than its {ran} operations, so one may "
                                  f"have run {BASE} times more")

    def served(self, sent, answered, account, slot, group, node, term, epoch, version):
        self.count["served"] += 1
        who = f"node {node} of group {group} (term {term}, slot's epoch {epoch})"
        self.version(sent, answered, account, version, who)
        if self.owners.setdefault((slot, epoch), group) != group:
            self.fail(f"slot {slot}: {who} served it, and at that epoch it is group {self.owners[slot, epoch]}'s")
        seen = self.places.setdefault(slot, Highest())
        high = seen.before(sent)
        if high and high[0] > (epoch, term):
            self.fail(f"slot {slot}: {who} served a request sent after {high[1]} had answered")
        elif high and high[0] == (epoch, term) and high[1] != who:
            self.fail(f"slot {slot}: {who} and {high[1]} both served it")
        seen.add(answered, (epoch, term), who)

    def seen(self, sent, answered, account, version):
        self.version(sent, answered, account, version, "somebody")

    def owner(self, _, epoch, slot, group):
        if self.owners.setdefault((slot, epoch), group) != group:
            self.fail(f"slot {slot}: group {self.owners[slot, epoch]} served it at epoch {epoch}, when it is {group}'s")

    def verdict(self, need):
        """0 passed, 1 failed, 2 not decided."""
        if self.ops:
            self.undecided.append(f"{len(self.ops)} operations without a read after them, such as {next(iter(self.ops))}")
        for what, n in {"operations": 1, **need}.items():
            if self.count[what] < n:
                self.undecided.append(f"{self.count[what]} {what}, fewer than {n}")
        print("counted:", ", ".join(f"{n} {what}" for what, n in sorted(self.count.items())))
        for name, all_ in (("FAILED", self.failed), ("not decided", self.undecided)):
            for why in all_[:20]:
                print(f"  {name}: {why}")
            if all_:
                print(f"{name}: {len(all_)} reasons")
                return 1 if name == "FAILED" else 2
        print("passed")
        return 0


def lines(path):
    """A log's events, each with its last time. Of a client that was killed the last line may be cut."""
    with open(path) as f:
        for line in f:
            if not line.endswith("\n"):
                return
            e = json.loads(line)
            yield e[2 if e[0] in ("read", "said", "served", "seen") else 1], e


def check(logs, need):
    c = Checker()
    for _, e in heapq.merge(*map(lines, logs), key=lambda x: x[0]):
        c.event(*e)
    return c.verdict(need)


def needs(text):
    return {what: int(n) for what, n in (x.split("=") for x in text.split(","))}


if __name__ == "__main__":
    args = sys.argv[1:]
    need = needs(args[1]) if args[:1] == ["--need"] else {}
    sys.exit(check(args[2:] if need else args, need))

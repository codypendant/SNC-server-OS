#!/usr/bin/env python3
"""The C++ behaviors the Rust engine must match (docs/RUST_BEHAVIOR_LIST.md).

    extract.py            check behaviors.tsv against the C++ source (CI)
    extract.py --update   refresh text and file:line, add new rows with empty columns
    extract.py --count    rows by stage, kind and Rust state

Script rows are found in the source by their id. Hand rows (kind "contract")
name an `anchor`, a piece of source text that must still exist once in `cpp`.
"""
import csv
import glob
import hashlib
import os
import re
import sys
from collections import Counter

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
TABLE = os.path.join(ROOT, "rust/parity/behaviors.tsv")
COLUMNS = ["id", "behavior", "cpp", "contract", "test", "rust", "stage", "gap", "anchor"]
CURATED = ["behavior", "contract", "test", "rust", "stage"]
STAGES = {"0", "1", "2", "3", "4", "5", "none", "exempt"}
RUST = {"yes", "partial", "no", "n/a"}
PROGRAMS = {"tools/snc_server.cpp": "server", "tools/snc_witness.cpp": "witness", "tools/snc_ctl.cpp": "ctl"}
GUARANTEES = "docs/SNC_GUARANTEES.md"
# Names that never leave the process: not on disk, on the wire, in a reply or in a limit a caller can meet.
INTERNAL = set("""
    Gauge MsgKind MsgFlags ObjectFlags SbPlacement HistoryRead AuthorityRead Pressure State:RUNNING State:DOWN
    EntryState Phase Source Kind:LOCAL Msg ObjectHeader Waiter BatchReq kMsgInlineBytes kOpenReqId kObjectAlign
    Entry Gather BatchResp SlotReport
    KSt Sent Got Gate Role:PRIMARY PageMode AdoptRole kArenaAlign kHuge kTable kHex kMs kMax kOff kPage kBatch kBatchMax kBatchAnsweredApart kNoShard kMsgRespDurable
    kCacheUnproven kMaxEvents kReadChunk kInBuf kHistoryHead kObjectsPerStep kLongIterNs kCheckpointChunkReserve
""".split())

LEX = re.compile(r'//[^\n]*|/\*.*?\*/|"(?:\\.|[^"\\\n])*"|(?<![0-9a-fA-F])\'(?:\\.|[^\'\\\n])+\'', re.S)
STRING = re.compile(r'"((?:\\.|[^"\\\n])*)"')
LIMIT = r"_(ms|us|ns|s|bytes|pct)_?$|backlog|limit|deadline|timeout|budget|chunk|window"  # names of numbers that bound something
FORMAT = r"%[-0-9.#]*l*[a-z]"
# Text no caller, operator or disk sees: traces, names for them, and digit alphabets.
UNSEEN = re.compile(r'SNC_TRACE\(|proto_error\(|static_assert\(|ha::Caller \w+\(|start_tag\.emplace\(|"0123456789\w*"|#include[^\n]*')


def sources():
    files = []
    for pattern in (f"{top}/**/*.{end}" for top in ("src", "include", "tools") for end in ("cpp", "cc", "h", "hh", "hpp")):
        files += glob.glob(os.path.join(ROOT, pattern), recursive=True)
    return sorted(os.path.relpath(f, ROOT) for f in files if "seastar" not in f)


def load(path):
    """The file with comments blanked, every offset and line kept."""
    with open(os.path.join(ROOT, path)) as f:
        text = f.read()
    blank = lambda m: re.sub(r"[^\n]", " ", m[0]) if m[0].startswith("/") else m[0]
    return LEX.sub(blank, text)


def end_of(text, start, stop):
    """The offset where `stop` closes the expression that begins at start."""
    depth, i = 0, start
    while i < len(text):
        c = text[i]
        if c in "\"'" and (m := LEX.match(text, i)):
            i = m.end()
            continue
        if depth == 0 and c in stop:
            return i
        depth += (c in "([{") - (c in ")]}")
        i += 1
    return i


def literal(expr):
    """The string literals of an expression, with an ellipsis for what is computed."""
    out, last = "", 0
    for m in STRING.finditer(expr):
        between = expr[last:m.start()]
        if out and between.strip():
            out += "…"
        out += m[1]
        last = m.end()
    out = re.sub(r"\\n", " ", out).replace('\\"', "'").replace("\t", " ")
    return re.sub(r"\s+", " ", out).strip()


def slug(text):
    words = re.findall(r"[a-z0-9]+", re.sub(r"%[-0-9.]*[a-z]+", " ", text.lower()))
    return "-".join(words[:6]) + "-" + hashlib.sha1(text.encode()).hexdigest()[:4]


def extract():
    rows, places = {}, Counter()

    def add(key, behavior, path, text, pos):
        said, _ = rows.setdefault(key, ([], f"{path}:{text.count(chr(10), 0, pos) + 1}"))
        said.append(behavior)
        places[key] += 1

    texts = {path: load(path) for path in sources()}
    copied = {n for t in texts.values() for n in re.findall(r"sizeof\((\w+)\)", t)}
    copied |= {m[1] for t in texts.values() for m in re.finditer(r"\b([A-Z]\w+) (\w+)(?:\{[^;]*\})?;", t) if f"sizeof({m[2]})" in t}
    copied -= INTERNAL
    sizes = dict(re.findall(r"sizeof\((\w+)\) == (\d+)", " ".join(texts.values())))
    where = {n: [t for t in texts.values() if f"struct {n} {{" in t] for n in copied}
    for path, text in texts.items():
        base = os.path.basename(path).split(".")[0]
        put = lambda key, behavior, pos: add(key, behavior, path, text, pos)
        taken = []  # spans whose strings already have a row, or need none

        if path in PROGRAMS:
            program = PROGRAMS[path]
            for m in re.finditer(r'== "(--?[a-z0-9][a-z0-9-]*)"', text):
                put(f"flag.{program}.{m[1]}", f"snc_{program} {m[1]}", m.start())
                taken.append(m.span())
            main = text.index("int main(")
            flags = text.index("for (int i = ", main)
            for m in re.finditer(r"([\w.]+) = ([^,;]+)[,;]", text[main:flags]):
                put(f"default.{program}.{m[1]}", f"snc_{program} starts with {m[1]} = {m[2]}", main + m.start())
        last = 0
        for m, code in exits(text, path in PROGRAMS):
            said, last = before(text, last, m.start()), m.end()
            who = PROGRAMS.get(path, base)
            put(f"exit.{who}.{code.replace(' ', '')}.{slug(said)}", f"{who} exits {code} after: {said}", m.start())

        for name, (pos, codes, times) in functions(text).items():
            if codes:
                put(f"status.{base}.{name}", f"{name} uses, in order: {' '.join(codes)}", pos)
            if times:
                put(f"time.{base}.{name}", f"{name} waits or counts, in order: {', '.join(times)}", pos)

        for m in re.finditer(r"enum (?:class )?(\w+)?(?: ?: [\w:]+)? \{", text):
            values = list(re.finditer(r"(?:^|,)\s*(\w+)\b(?:\s*=\s*([^,]+))?", text[m.end():end_of(text, m.end(), "}")]))
            name = m[1] or "codes"
            if path.endswith((".h", ".hh", ".hpp")) and not {name, f"{name}:{values[0][1]}"} & INTERNAL:
                value = -1
                for e in values:
                    value = " ".join(e[2].split()) if e[2] else int(value) + 1
                    put(f"enum.{base}.{name}.{e[1]}", f"{name} value {e[1]} = {value}", m.end() + e.start(1))

        for m in re.finditer(r"constexpr\s+(?:static\s+)?[\w:<>* ]+?[\s*](k[A-Z]\w*)(?:\[\d*\])?\s*=\s*([^;]+);", text):
            if m[1] not in INTERNAL:
                put(f"const.{base}.{m[1]}", f"{m[1]} = {' '.join(m[2].split())}", m.start())

        for m in re.finditer(r"struct (\w+) \{", text):
            fields = members(text[m.end():end_of(text, m.end(), "}")])
            if m[1] in copied and fields and not re.search(r"std::|\bbool |\*", fields):  # these cannot be copied out
                own = re.search(rf"sizeof\({m[1]}\) == (\d+)", text)
                size = f" is {own[1]} bytes" if own else f" is {sizes[m[1]]} bytes" if len(where[m[1]]) == 1 and m[1] in sizes else ""
                put(f"layout.{base}.{m[1]}", f"{m[1]}{size}: {fields}", m.start())

        for m in re.finditer(r"\bSIG(?!_)[A-Z0-9]+\b", text if path in PROGRAMS else ""):
            put(f"signal.{PROGRAMS[path]}.{m[0]}", f"snc_{PROGRAMS[path]} handles or sends {m[0]}", m.start())

        for m in re.finditer(r'"(SNC_[A-Z0-9_]+)"', text):
            put(f"env.{m[1]}", f"environment variable {m[1]}", m.start())
            taken.append(m.span())

        if re.match(r"src/|tools/snc_server|tools/control", path):
            for m in re.finditer(r'"(?:%s)?([/.][a-z][a-z_.%0-9-]+)"', text):
                put(f"file.{m[1]}", f"file or directory {m[1]}", m.start())
                taken.append(m.span())

        for m in re.finditer(r'\b(?:verb|what|cmd|line|sub|from|op) == "([A-Za-z0-9 -]+)"|(?:line\.rfind|c\.buf\.compare)\((?:0, 5, )?"([A-Z -]+)"', text):
            if path.startswith("tools/"):
                word = (m[1] or m[2]).strip()
                put(f"verb.{base}.{word.replace(' ', '-')}", f"{base}: request {word}", m.start())
                taken.append(m.span())

        taken += messages(text, path, base, put)
        if path.startswith("tools/"):
            reply_fields(text, base, put)
        if path != "include/snc/gauges.h":
            other_text(text, base, put, taken)
        else:
            names = text.index("kGaugeNames")
            for m in STRING.finditer(text, names, end_of(text, text.index("{", names) + 1, "}")):
                put(f"gauge.{m[1]}", f"GAUGES field {m[1]}", m.start())
        for m in re.finditer(r"struct (Config|RuntimeConfig) \{", text):
            if path.startswith("include/"):
                body = text[m.end():end_of(text, m.end(), "}")]
                body = re.sub(r"struct \w+ \{.*?\};", lambda s: " " * len(s[0]), body, flags=re.S)
                for f in re.finditer(r"^ +[\w:<>, ]+?[ >](\w+)(?: = [^;]+|\{\})?;", body, re.M):
                    owner = {"snc": "Engine", "net": "NetServer"}.get(base, "Runtime")
                    key = f"config.{f[1]}" if owner == "Engine" else f"config.{owner}.{f[1]}"
                    put(key, f"{owner}::Config {' '.join(f[0].split()).rstrip(';')}", m.end() + f.start(1))
        declared = r"(?:\b(?:u\d+|i\d+|int|unsigned|double|size_t) |, )" if path.endswith((".h", ".hh", ".hpp")) else r"\b"
        for m in re.finditer(declared + r"((?!k[A-Z])[a-z]\w*) = ((?![01][;,)])\d[\d'a-z <*]*)(?=[;,)])", text):
            if len(m[1]) == 1 or f"default.{PROGRAMS.get(path)}.{m[1]}" in rows or path.endswith(".cpp") and not re.search(LIMIT, m[1]):
                continue
            if not {f"config.{m[1]}", f"config.Runtime.{m[1]}", f"config.NetServer.{m[1]}"} & rows.keys():
                put(f"default.{base}.{m[1]}", f"{m[1]} = {' '.join(m[2].split())}", m.start(1))
    with open(os.path.join(ROOT, GUARANTEES)) as f:
        text = f.read()
    for m in re.finditer(r"^\| (AFR-G-\d+) \| (.+?) \| ", text, re.M):
        plain = re.sub(r"[*`]", "", m[2])
        add(f"guarantee.{m[1]}", " ".join(plain.split()), GUARANTEES, text, m.start())
    out = {}
    for key, (said, cpp) in rows.items():
        many = places[key] > 1
        said = said if len(set(said)) > 1 else said[:1]  # a repeated value counts when the others differ
        out[key] = (" | ".join(said) + (f" ({places[key]} places)" if many else ""), cpp)
    return out


def functions(text):
    """For each function, the status, refusal and application codes and the durations in it, in order."""
    out, at = {}, ("declarations", 0)
    find = re.compile(r"^(?:  )?(?![ #}]|using |return |else |static_assert)[^\n(;={]*?\b(?!(?:if|for|while|switch|catch)\b)(\w+)"
                      r"\((?=[^;{\[]*\)[^;{(\[]*(?::[^;\[]*?\)\s*)?\{)"
                      r"|\bStatus::(\w+)|\b(k(?:Refused|App[A-Z])\w+)\b(?! =)|\b((?:hours|minutes|seconds|milliseconds|microseconds)\([\d']+\))", re.M)
    for m in find.finditer(text):
        if m[1]:
            at = (m[1], m.start())
        else:
            _, codes, times = out.setdefault(at[0], (at[1], [], []))
            (times if m[4] else codes).append(m[2] or m[3] or m[4])
    return out


def exits(text, program):
    """Each place that ends the process, in order, with its status."""
    found = list(re.finditer(r"_?exit\((\d+)\)|StartExit\{(\d+)\}", text))
    returned = re.compile(r"\breturn (?:[^;{}]*\? )?(\d+(?: : \d+)?);")
    for f in re.finditer(r"^int \w+\(", text, re.M) if program else ():
        body = text.index("{", f.end())
        found += returned.finditer(text, body, end_of(text, body + 1, "}"))
    return [(m, next(filter(None, m.groups()))) for m in sorted(found, key=lambda m: m.start())]


def before(text, start, pos):
    """What leads to an exit at pos: the last statement with a text since start, or else the code before it."""
    part = text[start:pos]
    plain = STRING.sub(lambda m: "_" * len(m[0]), part)
    for m in reversed(list(re.finditer(r"[^;{}]+", plain))):
        said = literal(part[m.start():m.end()])
        if len(re.findall("[A-Za-z]", said)) > 3:
            return said
    return " ".join(part.split())[-120:]


def members(body):
    """The fields of a struct in order, without its functions."""
    out = []
    for part in re.sub(r"\{[^{}]*\}", ";", body).split(";"):
        part = " ".join(part.split())
        if part and "(" not in part and not part.startswith(("static ", "using ", "constexpr ")):
            out.append(part)
    return "; ".join(out)


def branch(text, at):
    """The offset of the first statement of the branch whose `else` ends at `at`."""
    while m := re.compile(r"\s*(?:if|for|while)\s*(?:constexpr\s*)?\(").match(text, at):
        at = end_of(text, m.end(), ")") + 1
    return re.compile(r"\s*(?:\[\[\w+\]\]\s*)?\{?\s*").match(text, at).end()


def messages(text, path, base, put):
    """Rows for what is thrown, printed or returned. Gives the spans it read, logs included."""
    taken, after_else = [], {branch(text, m.end()) for m in re.finditer(r"\belse\b", text)}
    calls = (r"throw std::\w+(\()|\b(?:storage_fatal|fatal|die|refused|contract_violation)(\()"
             r"|std::(?:fprintf\(stderr|printf(?=\())([,(])")
    for m in re.finditer(calls, text):
        end = end_of(text, m.end(), ")")
        taken.append((m.start(), end))
        said = literal(text[m.end():end])
        if len(re.findall("[A-Za-z]", re.sub("%[-0-9.]*l*[a-z]+", "", said))) < 4:
            continue
        if m[1]:
            kind = "refuse"
        elif m[2]:
            kind = "fatal"
        else:
            # An if and its else can print one text each and share the return after them.
            tail, shared = end, m.start() in after_else
            while other := re.compile(r"\);\s*\}?\s*else\b").match(text, tail):
                at = branch(text, other.end())
                if not text.startswith("std::fprintf(stderr,", at):
                    break
                tail, shared = end_of(text, at + 20, ")"), True
            leaves = r"return\b|" + (r"\}\s*return (?:[1-9]|false|nullptr)|" if shared else "") + \
                r"\}?\s*(?:std::_?exit|::_?exit|std::abort|throw|usage)"
            after = re.compile(r"\);\s*(?:std::fflush\(\w+\);\s*)?(?:" + leaves + ")").match(text, tail)
            kind = "refuse" if after else "log" if "stderr" in m[0] else "print"
        if kind == "log" or "debug:" in said:  # log wording may differ
            continue
        put(f"{kind}.{base}.{slug(said)}", said, m.start())
    if not path.startswith("tools/"):
        return taken
    for m in re.finditer(r"\b(?:return|reply \+?=|last =|why =)\s+(?!proto_error)(?=[^;]*\")", text):
        end = end_of(text, m.end(), ";")
        said = literal(text[m.end():end].split("{")[0])
        if len(said) >= 2 and said not in ("prefix", "seq", "0123456789", "0123456789abcdefABCDEF"):
            taken.append((m.start(), end))
            put(f"reply.{base}.{slug(said)}", said, m.start())
    return taken


def other_text(text, base, put, taken):
    """Every string that no other rule read, so that a new way to write a reply still gets a row."""
    taken += [(m.start(), m.end() if m[0][0] in '"#' else end_of(text, m.end(), ")")) for m in UNSEEN.finditer(text)]
    done = 0
    for m in LEX.finditer(text):
        if m[0][0] != '"' or m.start() < done or any(a <= m.start() < b for a, b in taken):
            continue
        done = end_of(text, m.end(), ";{}),")
        said = literal(text[m.start():done])
        plain = re.sub(rf"[\w.%]+=(?={FORMAT})|{FORMAT}", "", said)
        if len(re.findall("[A-Za-z0-9]", plain)) > 2 or len(re.findall(FORMAT, said)) > 2:
            put(f"text.{base}.{slug(said)}", said, m.start())


def reply_fields(text, base, put):
    for m in re.finditer(r"snprintf\(", text):
        said = literal(text[m.end():end_of(text, m.end(), ")")])
        for f in re.finditer(rf"(?:^| )(?:s%u\.)?([a-z_0-9]+)=({FORMAT})", said):
            where = re.findall(r'line == "([A-Z]+)"|auto (health) = |string (gauges)_line\(', text[:m.start()])
            section = next((a or b or c for a, b, c in reversed(where)), "text").upper()
            put(f"field.{base}.{section}.{f[1]}", f"{section} field {f[1]}={f[2]}", m.start())


def read_table():
    if not os.path.exists(TABLE):
        return []
    with open(TABLE, newline="") as f:
        return list(csv.DictReader(f, delimiter="\t", quoting=csv.QUOTE_NONE))


def anchored(row, texts):
    path = row["cpp"].split(":")[0]
    if path not in texts:
        texts[path] = load(path) if os.path.exists(os.path.join(ROOT, path)) else ""
    squeezed = texts[path]
    return [squeezed.count("\n", 0, m.start()) + 1
            for m in re.finditer(r"\s+".join(map(re.escape, row["anchor"].split())), squeezed)]


def main():
    found, table, problems, texts = extract(), read_table(), [], {}
    ids = Counter(r["id"] for r in table)
    problems += [f"{i}: {n} rows with this id" for i, n in ids.items() if n > 1]
    if "--count" in sys.argv:
        for column in ("stage", "rust"):
            print(column, dict(sorted(Counter(r[column] for r in table).items())))
        print("kind", dict(Counter(r["id"].split(".")[0] for r in table).most_common()))
        return 0
    if "--update" in sys.argv:
        for row in table:
            if row["id"] in found:
                behavior, cpp = found[row["id"]]
                row |= {"behavior": behavior, "cpp": cpp} | ({} if row["behavior"] == behavior else {"rust": ""})
            elif row["anchor"] and (lines := anchored(row, texts)):
                row["cpp"] = f"{row['cpp'].split(':')[0]}:{lines[0]}"
        for key, (behavior, cpp) in found.items():
            if key not in ids:
                table.append(dict.fromkeys(COLUMNS, "") | {"id": key, "behavior": behavior, "cpp": cpp})
        table.sort(key=lambda r: r["id"])
        with open(TABLE, "w", newline="") as f:
            w = csv.DictWriter(f, COLUMNS, delimiter="\t", quoting=csv.QUOTE_NONE, quotechar=None, lineterminator="\n")
            w.writeheader()
            w.writerows(table)
    ids = {r["id"] for r in table}
    problems += [f"{k}: in the C++ source ({v[1]}) but not in the table" for k, v in found.items() if k not in ids]
    for row in table:
        if row["anchor"]:
            if len(anchored(row, texts)) != 1:
                problems.append(f"{row['id']}: its anchor is not in {row['cpp']} exactly once")
        elif row["id"] not in found:
            problems.append(f"{row['id']}: no longer in the C++ source (was {row['cpp']})")
        elif row["behavior"] != found[row["id"]][0]:
            problems.append(f"{row['id']}: now {found[row['id']][0]!r}, the table has {row['behavior']!r}")
        blank = [c for c in CURATED if not row[c]]
        if blank:
            problems.append(f"{row['id']}: empty {', '.join(blank)}")
        elif row["stage"] not in STAGES or row["rust"] not in RUST:
            problems.append(f"{row['id']}: unknown stage {row['stage']!r} or Rust state {row['rust']!r}")
    exits_of = {r["id"].split(".", 3)[-1]: r for r in table if re.match(r"exit\.(?!engine\.9\.)", r["id"])}  # 9: a debug crash
    for row in table:
        twin = exits_of.get(row["id"].split(".")[-1]) if row["id"].startswith("refuse.") else None
        if twin and twin["cpp"].split(":")[0] == row["cpp"].split(":")[0] and [twin["stage"], twin["rust"]] != [row["stage"], row["rust"]]:
            problems.append(f"{row['id']}: stage or Rust state differs from {twin['id']}")
    for p in problems:
        print(p)
    print(f"{len(table)} rows, {len(problems)} problems")
    if problems:
        print('After a C++ change, correct the table: docs/RUST_BEHAVIOR_LIST.md, "Keeping it true"')
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main())

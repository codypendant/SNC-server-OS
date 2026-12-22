"""tools/build_openssl.sh --advisories: refuses empty or unusable metadata and an advisory covering the pin
unless it is waived, unexpired and unchanged."""
import json
import os
import subprocess
import tempfile

SCRIPT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "tools", "build_openssl.sh")
FIXTURE = os.path.join(os.path.dirname(os.path.abspath(__file__)), "fixtures", "openssl", "CVE-2026-95690.json")


def check(files, pin="3.5.10", today="2026-12-22"):
    with tempfile.TemporaryDirectory(prefix="snc-ossl-") as d:
        for name, body in files.items():
            with open(f"{d}/{name}", "w") as f:
                f.write(body if isinstance(body, str) else json.dumps(body))
        r = subprocess.run(["bash", SCRIPT, "--advisories", d, pin, today], capture_output=True, text=True)
        return r.returncode, r.stderr


def cve(lo, **hi):
    return {"containers": {"cna": {"affected": [{"versions": [dict(version=lo, status="affected", **hi)]}]}}}


def fill(extra):
    files = {f"CVE-2020-{i}.json": cve("1.1.1", lessThan="1.1.1w") for i in range(120)}
    files["CVE-2025-1.json"] = cve("3.5.0", lessThan="3.5.4")
    files.update(extra)
    return files


def main():
    rc, err = check({})
    assert rc != 0 and "unusable" in err, err
    rc, err = check({f"CVE-2026-{i}.json": {} for i in range(150)})
    assert rc != 0 and "unusable" in err, err
    rc, err = check({f"CVE-2020-{i}.json": cve("1.1.1", lessThan="1.1.1w") for i in range(150)})
    assert rc != 0 and "unusable" in err, err  # nothing on the pin's release line
    rc, err = check(fill({}))
    assert rc == 0, err
    for hi in ({"lessThan": "3.5.11"}, {"lessThanOrEqual": "3.5.10"}, {}):
        lo = "3.5.10" if not hi else "3.5.0"
        rc, err = check(fill({"CVE-2026-9.json": cve(lo, **hi)}))
        assert rc != 0 and "CVE-2026-9" in err, (hi, err)
    rc, err = check(fill({"CVE-2026-9.json": cve("3.5.0", lessThan="3.5.10")}))
    assert rc == 0, err
    waived = {"CVE-2026-95690.json": open(FIXTURE).read()}
    for today in ("2026-12-22", "2027-02-09"):
        rc, err = check(fill(waived), today=today)
        assert rc == 0, (today, err)
    rc, err = check(fill(waived), today="2027-02-10")
    assert rc != 0 and "CVE-2026-95690" in err, err
    rc, err = check(fill({"CVE-2026-95690.json": waived["CVE-2026-95690.json"] + "\n"}))
    assert rc != 0 and "CVE-2026-95690 changed" in err, err
    rc, err = check(fill({**waived, "CVE-2026-9.json": cve("3.5.0", lessThan="3.5.11")}))
    assert rc != 0 and "CVE-2026-9" in err and "95690" not in err, err
    print("test_build_openssl: ok")


if __name__ == "__main__":
    main()

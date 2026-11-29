import json
import sys

from tracka import campaign


def test_fails_closed(tmp_path, monkeypatch, capsys):
    monkeypatch.setenv("TRACKA_RUNS", str(tmp_path / "runs"))
    monkeypatch.setattr(campaign, "SETS", {"t": ["no-such-arm", ("ref", ["A01"])]})
    ledger = tmp_path / "budget.json"
    ledger.write_text(json.dumps({"vm_started": 0}))
    out = tmp_path / "out"
    monkeypatch.setattr(sys, "argv", ["campaign", str(out), str(ledger), "t"])
    try:
        campaign.main()
    except SystemExit as e:
        assert e.code == 1
    else:
        raise AssertionError("an incomplete campaign must exit 1")
    s = json.loads((out / "summary.json").read_text())
    assert not s["complete"]
    bad = s["no-such-arm"]
    assert bad["exit"] != 0 and not bad["complete"]
    assert bad["verdicts"] == {"unresolved": 114}
    assert len(bad["missing_as_unresolved"]) == 114
    ref = s["ref"]
    assert ref["exit"] == 0 and ref["complete"]
    assert ref["verdicts"] == {"unresolved": 2}
    rows = [json.loads(x) for x in (out / "ref.jsonl").read_text().splitlines()]
    assert {r["harness"]["why"] for r in rows} == {"run-set or VM-budget cap"}
    assert capsys.readouterr().out.splitlines()[-1].startswith("INCOMPLETE")

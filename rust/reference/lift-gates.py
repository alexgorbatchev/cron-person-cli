"""Hosted diagnostics for individual gates in the actual lift's isolated layout."""

import argparse
import importlib.util
import json
from pathlib import Path
import shutil


SPEC = importlib.util.spec_from_file_location("lift_gate_application", Path(__file__).with_name("actual-application-lift.py"))
APP = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(APP)
DEFAULT_UNITS = ("crontab-sync", "store", "crontab", "dashboard", "display", "filelock", "history")


def select_units(text):
    units = tuple(text.split(",")) if text else DEFAULT_UNITS
    APP.require(units and len(set(units)) == len(units)
                and all(unit in DEFAULT_UNITS for unit in units), "unknown or duplicated gate unit")
    return units


def isolated_sources(project, destination):
    """Match lift's crate/input copy; retain references only in the original tree."""
    APP.require(not destination.exists(), "isolated gate destination already exists")
    destination.mkdir()
    crates = APP.closure(project)
    for source in crates:
        target = destination / source.relative_to(project)
        shutil.copytree(source, target, ignore=shutil.ignore_patterns("target", ".git", ".rust-anything"))
        manifest = target / "rust-anything.json"
        if manifest.is_file():
            value = json.loads(manifest.read_bytes())
            if value.get("schema") == "rust-anything/bridge@1":
                root = (source / value["root"]).resolve(strict=True)
                APP.require(root.is_relative_to(project), "bridge reference root leaves original source")
                value["root"] = str(root)
                manifest.write_text(json.dumps(value, indent=2) + "\n", encoding="utf-8")
    for name in APP.SOURCE_INPUTS:
        source = APP.regular(project / name)
        target = destination / name
        target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(source, target)
    return {str(path.relative_to(project)): APP.inventory(destination / path.relative_to(project)) for path in crates}


def gate_result(raw, exit_code):
    value = json.loads(raw)
    APP.require(isinstance(value, dict) and set(value) == {"passed", "checks"}
                and type(value["passed"]) is bool and isinstance(value["checks"], list) and value["checks"],
                "incomplete gate result")
    for check in value["checks"]:
        APP.require(isinstance(check, dict) and isinstance(check.get("name"), str) and check["name"]
                    and type(check.get("passed")) is bool and isinstance(check.get("detail"), str),
                    "gate check is missing its detailed result")
    APP.require(value["passed"] == all(check["passed"] for check in value["checks"])
                and exit_code == (0 if value["passed"] else 1), "gate status contradicts checks or exit status")
    return value


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("evidence", "work", "tool"):
        parser.add_argument("--" + name, required=True, type=Path)
    parser.add_argument("--units", default="")
    args = parser.parse_args()
    units = select_units(args.units)
    evidence, work = args.evidence.resolve(), args.work.resolve()
    APP.require(evidence.is_relative_to(APP.ROOT / ".state") and work.is_relative_to(APP.ROOT / ".tmp"),
                "diagnostic paths must be invocation-owned project state/scratch")
    APP.require(not evidence.exists() and not work.exists(), "diagnostic destination already exists")
    evidence.mkdir(parents=True)
    qualification = APP.Qualification(evidence, work, args.tool)
    qualification.run.install()
    results = {}
    try:
        qualification.stage()
        qualification.identity()
        qualification.refresh_originals(tuple(unit for unit in units if unit in {"crontab", "display", "dashboard"}))
        isolated = work / "gate-stage"
        sources = isolated_sources(qualification.project, isolated)
        APP.write_json(evidence / "gate-stage-source.json", sources)
        for unit in units:
            raw = qualification.run.command("gate-" + unit,
                [qualification.tool, "gate", isolated / f"rust/{unit}-rs", "--json",
                 "--rust-source-root", isolated], timeout=1200, codes=(0, 1))
            results[unit] = gate_result(raw, qualification.run.rows[-1]["exit"])
        qualification.check_immutable()
        APP.write_json(evidence / "gate-diagnostics.json", {"schema": "cron-person/lift-gates@1",
            "diagnostics_complete": True, "lift_accepted": False, "units": results,
            "tool": qualification.tool_identity, "source_before": qualification.before})
        APP.require(all(value["passed"] for value in results.values()), "one or more isolated unit gates fail; full raw diagnostics retained")
    except BaseException as failure:
        APP.write_json(evidence / "incomplete.json", {"complete": False, "lift_accepted": False,
            "error": f"{type(failure).__name__}: {failure}", "completed_units": list(results), "retained_work": str(work)})
        raise
    finally:
        qualification.run.restore()


if __name__ == "__main__":
    main()

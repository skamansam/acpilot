#!/usr/bin/env python3
"""Check the two facts a documentation page is most likely to get stale.

A phase pill says how far a page's subject has flown. `TODO.md` says how far
that phase has got, from the boxes its tickets tick. A route list says which
endpoints answer. `crates/acpilotd/src` says which routes the daemon registers.
Neither claim has a compiler, and both are read as promises, so a script checks
them instead of a reviewer's memory.

What is checked:

- The pill in a page's header block, when its line names a phase (`P4.5`) or a
  ticket (`P4.5-10`). The pill and the boxes have to agree: `flying` when every
  ticket is ticked, `boarding` while the phase is half done, `hangar` before it
  starts. A line that cites several codes whose states disagree is left alone,
  because no single pill can equal all of them.
- The route lists on the API page. A route under `Today` or `Remote drivers` has
  to be registered, with the method the list names. A route under `Planned` must
  not be registered, because that is what "planned" means.

Run it with no arguments from the repository root. It reads its sources from
the repository, so a CI runner and a laptop see the same files.

Exit status is 1 with one line per disagreement. A person resolves it in the
page, or ships the route or the ticket. The script writes nothing.
"""

from __future__ import annotations

import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
TODO = ROOT / "TODO.md"
DAEMON = ROOT / "crates" / "acpilotd" / "src"
DOCS = ROOT / "site" / "src" / "content" / "docs"
API_PAGE = DOCS / "flight-deck" / "api.md"

PILL = re.compile(r'<span class="pill pill--(flying|boarding|hangar)">.*?</span>')
CODE = re.compile(r"\bP(\d+(?:\.\d+)?)(?:-(\d+))?\b")
BOX = re.compile(r"^\s*-\s*\[([ x])\]", re.M)
PHASE_HEADING = re.compile(r"^## .*\(P(\d+(?:\.\d+)?)\)", re.M)
TICKET_BOX = re.compile(r"^\s*-\s*\[([ x])\]\s*\*\*P(\d+(?:\.\d+)?)-(\d+)", re.M)
ROUTE = re.compile(r"\.route\(\s*\"([^\"]+)\"")
METHOD = re.compile(r"\b(get|post|put|patch|delete|head|options)\s*\(")
CLAIM = re.compile(r"^([A-Z]{2,7}(?:/[A-Z]{2,7})*)\s+(/\S*)$")


def phase_states() -> dict[str, str]:
    """The state of every phase, from the boxes its section ticks."""
    text = TODO.read_text()
    # A phase ends at the next heading of any kind. The sections after the last
    # phase (cross-cutting work) are not its tickets.
    headings = list(re.finditer(r"^## ", text, re.M))
    states: dict[str, str] = {}
    for index, heading in enumerate(headings):
        phase = PHASE_HEADING.match(text, heading.start())
        if phase is None:
            continue
        end = headings[index + 1].start() if index + 1 < len(headings) else len(text)
        section = text[heading.end() : end]
        done = len(re.findall(r"^\s*-\s*\[x\]", section, re.M))
        open_ = len(re.findall(r"^\s*-\s*\[ \]", section, re.M))
        if done == 0 and open_ == 0:
            continue
        if open_ == 0:
            states[phase.group(1)] = "flying"
        elif done == 0:
            states[phase.group(1)] = "hangar"
        else:
            states[phase.group(1)] = "boarding"
    return states


def ticket_states(phases: dict[str, str]) -> dict[tuple[str, str], str]:
    """The state of each ticket. An unticked ticket is as far as its phase."""
    states: dict[tuple[str, str], str] = {}
    for box, phase, ticket in TICKET_BOX.findall(TODO.read_text()):
        states[(phase, ticket)] = "flying" if box == "x" else phases.get(phase, "hangar")
    return states


def registered_routes() -> dict[str, set[str]]:
    """Every path the daemon registers, with the methods it answers."""
    routes: dict[str, set[str]] = {}
    for source in DAEMON.rglob("*.rs"):
        text = source.read_text()
        for match in ROUTE.finditer(text):
            # The handler follows the path, and can run over several lines.
            start = match.end()
            depth = 1
            cursor = start
            while cursor < len(text) and depth:
                if text[cursor] == "(":
                    depth += 1
                elif text[cursor] == ")":
                    depth -= 1
                cursor += 1
            handlers = text[start:cursor]
            routes.setdefault(match.group(1), set()).update(METHOD.findall(handlers))
    return routes


def header_pills(page: Path) -> list[tuple[str, str]]:
    """The pills in the page's opening block, each with the line that cites it.

    The block is what sits between the front matter and the first blank line. A
    pill in a section further down is not the page's own claim.
    """
    lines = page.read_text().splitlines()
    if lines and lines[0].strip() == "---":
        try:
            close = lines.index("---", 1)
        except ValueError:
            return []
        lines = lines[close + 1 :]
    block: list[str] = []
    for line in lines:
        if not line.strip():
            if block:
                break
            continue
        block.append(line)
    pills: list[tuple[str, str]] = []
    for line in block:
        spans = list(PILL.finditer(line))
        for index, span in enumerate(spans):
            end = spans[index + 1].start() if index + 1 < len(spans) else len(line)
            pills.append((span.group(1), line[span.end() : end]))
    return pills


def check_pills(phases: dict[str, str], tickets: dict[tuple[str, str], str]) -> list[str]:
    problems: list[str] = []
    for page in sorted(DOCS.rglob("*")):
        if page.suffix not in (".md", ".mdx") or not page.is_file():
            continue
        for pill, citation in header_pills(page):
            codes = CODE.findall(citation)
            if not codes:
                continue
            expected: list[str] = []
            for phase, ticket in codes:
                if ticket:
                    key = (phase, ticket)
                    if key not in tickets:
                        problems.append(
                            f"{page.relative_to(ROOT)}: P{phase}-{ticket} is not a ticket in TODO.md"
                        )
                        expected = []
                        break
                    expected.append(tickets[key])
                else:
                    if phase not in phases:
                        problems.append(
                            f"{page.relative_to(ROOT)}: P{phase} has no phase section in TODO.md"
                        )
                        expected = []
                        break
                    expected.append(phases[phase])
            if not expected or len(set(expected)) != 1:
                # No code, an unknown code, or codes that disagree: the pill
                # cannot be compared with a single state.
                continue
            if pill != expected[0]:
                named = ", ".join(f"P{phase}" + (f"-{ticket}" if ticket else "") for phase, ticket in codes)
                problems.append(
                    f"{page.relative_to(ROOT)}: pill says {pill}, TODO.md says {expected[0]} for {named}"
                )
    return problems


def section(text: str, title: str) -> str | None:
    headings = list(re.finditer(r"^## (.+)$", text, re.M))
    for index, heading in enumerate(headings):
        if heading.group(1).strip() != title:
            continue
        end = headings[index + 1].start() if index + 1 < len(headings) else len(text)
        return text[heading.end() : end]
    return None


def route_claims(body: str) -> list[tuple[set[str], str]]:
    claims: list[tuple[set[str], str]] = []
    for token in re.findall(r"`([^`\n]+)`", body):
        match = CLAIM.match(token.strip())
        if not match:
            continue
        methods = set(match.group(1).split("/"))
        path = match.group(2).split("?")[0]
        claims.append((methods, path))
    return claims


def check_routes() -> list[str]:
    text = API_PAGE.read_text()
    routes = registered_routes()
    problems: list[str] = []
    for title in ("Today", "Remote drivers"):
        body = section(text, title)
        if body is None:
            problems.append(f"{API_PAGE.relative_to(ROOT)}: no section called {title}")
            continue
        for methods, path in route_claims(body):
            if path not in routes:
                problems.append(
                    f'{API_PAGE.relative_to(ROOT)}: "{title}" lists {path}, which the daemon does not register'
                )
                continue
            if "WS" in methods:
                # A WebSocket upgrade is registered as a GET. Here the path is
                # the claim. The upgrade has no method of its own.
                continue
            missing = {method.lower() for method in methods} - routes[path]
            if missing:
                problems.append(
                    f'{API_PAGE.relative_to(ROOT)}: "{title}" lists '
                    f'{" ".join(sorted(missing)).upper()} {path}, '
                    f"but the daemon registers {path} as {' '.join(sorted(routes[path])).upper()}"
                )
    planned = section(text, "Planned")
    if planned is None:
        problems.append(f"{API_PAGE.relative_to(ROOT)}: no section called Planned")
    else:
        for _, path in route_claims(planned):
            if path in routes:
                problems.append(
                    f'{API_PAGE.relative_to(ROOT)}: "Planned" lists {path}, but the daemon registers it'
                )
    return problems


def main() -> int:
    phases = phase_states()
    tickets = ticket_states(phases)
    problems = check_pills(phases, tickets) + check_routes()
    if problems:
        for problem in problems:
            print(problem)
        print(f"docs-facts: {len(problems)} disagreement(s)")
        return 1
    print(f"docs-facts: pills agree with {len(phases)} phases and routes agree with the daemon")
    return 0


if __name__ == "__main__":
    sys.exit(main())

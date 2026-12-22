#!/usr/bin/env python3
"""Finds semicolons in the project's own writing (docs, comments and messages), which it
doesn't use: a full stop, a comma or a colon reads easier. Code that needs them is left
alone, so in a string it only looks at what reads like a sentence and may miss one.

Prints each as file:line, and fails if there are any. scripts/lint.sh runs it.
  python3 scripts/no-semicolons.py [folder]
"""
import re
import subprocess
import sys
from pathlib import Path

# Not our writing: what dot push saves, others' licences, old design notes, built files.
SKIP = re.compile(r"^(setup/|licenses/|LICENSE|docs/superpowers/|package-lock\.json|Cargo\.lock"
                  r"|site/(commands|apps)\.json)")
RUST = re.compile(r'(?P<comment>//[^\n]*(?:\n[ \t]*//[^\n]*)*|/\*.*?\*/)'
                  r'|b?r(?P<h>#+)".*?"(?P=h)|b?r"[^"]*"|b?"(?:\\.|[^"\\])*"'
                  r"|'(?:\\.|[^'\\\n])'", re.S)
SCRIPT = re.compile(r'(?P<comment>(?<![:\w])//[^\n]*(?:\n[ \t]*//[^\n]*)*|/\*.*?\*/)'
                    r'|"(?:\\.|[^"\\\n])*"|`[^`]*`', re.S)
MARKUP = re.compile(r"(?P<comment><!--.*?-->|(?<=>)[^<>]+(?=<))", re.S)
STRING = re.compile(r'"(?:\\.|[^"\\])*"|\'[^\']*\'')
HTML_CHARACTER = re.compile(r"&(?:#\w+|[a-zA-Z]+);")
CODE_IN_TICKS = re.compile(r"`[^`\n]*`")
# A string with one of these is a command, a style sheet or a program, not a sentence.
CODE = re.compile(r"\becho [\"'$\\\w]|\bexit [$\\\d]|\b(source|import|exec|printf|print)\b[ (]|\breturn \d"
                  r"|\bthen\b [\w$]+=|[\w-]+: [^;{}]+;[^{}]*\}|\w=[\w\"$]*\"?;|\w\(\)|\]\)|\\1|=\$\?|needs_\w+"
                  r"|check_system|\bs[/#|]|xml_ok|\bshift\b|DOTFILES\b.*>>|sleep [\d.]+;|\{print")


def writing(name, text):
    """(start, end, is a string) of each piece of writing in a file."""
    kind = name.rsplit(".", 1)[-1]
    if kind in ("rs", "js", "mjs", "css", "jsonc", "html", "xml", "policy", "svg"):
        rule = RUST if kind == "rs" else MARKUP if kind in ("html", "xml", "policy", "svg") else SCRIPT
        for m in rule.finditer(text):
            if m["comment"] or m[0][0] != "'":
                yield m.start(), m.end(), not m["comment"]
        return
    start, code = 0, False
    for line in text.splitlines(keepends=True):
        end = start + len(line)
        if kind == "md":
            if line.lstrip().startswith("```"):
                code = not code
            elif not code:
                yield start, end, False
            elif m := re.search(r"(?:^|\s)#\s", line):   # a comment in a command block
                yield start + m.start(), end, False
        else:
            m = re.search(r"(?:^|\s)#(?!!)", line)
            cut = m.start() if m else len(line)
            if m:
                yield start + cut, end, False
            for q in STRING.finditer(line[:cut]):
                yield start + q.start(), start + q.end(), True
        start = end


def semicolons(name, text):
    """Where the semicolons in a file's writing are."""
    fine = {m.end() - 1 for m in HTML_CHARACTER.finditer(text)}
    if not name.endswith((".js", ".mjs")):
        for m in CODE_IN_TICKS.finditer(text):
            fine.update(range(m.start(), m.end()))
    found = set()
    for start, end, string in writing(name, text):
        piece = text[start:end]
        for m in re.finditer(r"(?<=[^\s;]);(?=\s|\\n|\"|$)", piece):
            after = re.sub(r"^(?:\s|\\n|\\\n|//[/!]?|#|\*(?!/))*", "", piece[m.end():])
            if start + m.start() in fine or not after:
                continue
            if string and (CODE.search(piece) or not re.match(r"[\w({`*“]", after)):
                continue
            found.add(start + m.start())
    return sorted(found)


def main():
    root = Path(sys.argv[1] if len(sys.argv) > 1 else Path(__file__).resolve().parent.parent)
    files = subprocess.run(["git", "-C", str(root), "ls-files", "-z", "--cached", "--others", "--exclude-standard"],
                           capture_output=True, text=True, check=True).stdout.split("\0")
    bad = 0
    for name in sorted(set(files)):
        if not name or SKIP.match(name) or not (root / name).is_file():
            continue
        try:
            text = (root / name).read_text(encoding="utf-8")
        except UnicodeDecodeError:
            continue   # a picture
        for at in semicolons(name, text):
            line = text.count("\n", 0, at) + 1
            print(f"{name}:{line}: {' '.join(text[max(0, at - 50):at + 40].split())}")
            bad += 1
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())

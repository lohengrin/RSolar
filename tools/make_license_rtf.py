"""Convert LICENSE (plain text) to installer/windows/license.rtf for the MSI license page.

Usage: python tools/make_license_rtf.py
"""
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent


def escape(line: str) -> str:
    out = []
    for ch in line.rstrip("\r\n"):
        if ch in "\\{}":
            out.append("\\" + ch)
        elif ord(ch) < 128:
            out.append(ch)
        else:
            code = ord(ch)
            if code > 32767:
                code -= 65536
            out.append(f"\\u{code}?")
    return "".join(out)


def main():
    text = (ROOT / "LICENSE").read_text(encoding="utf-8")
    body = "\\par\n".join(escape(l) for l in text.splitlines())
    rtf = "{\\rtf1\\ansi\\deff0{\\fonttbl{\\f0\\fmodern Courier New;}}\\f0\\fs18\n" + body + "\n}\n"
    out = ROOT / "installer" / "windows" / "license.rtf"
    out.write_text(rtf, encoding="ascii")
    print("wrote", out)


if __name__ == "__main__":
    main()

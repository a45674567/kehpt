# Recognising an Open Media List file

**The `.ml` suffix is shared.** Open Media List 0.5 uses it for a custom text format. Identify the draft by checking for the exact ASCII bytes `Open Media List 0.5\n` at offset zero. Here `\n` means a single LF byte (`0A`). A leading byte order mark or a CRLF first line fails this check. A matching first line only selects a parser. Validate the entire document before using its contents.

Offer an explicit **Open Media List** import action. A multi-version reader can also route the exact 0.3 or 0.4 header to its corresponding rules. For other headers, stop and report an unrecognised or unsupported format. Treat the document as data throughout. Never compile it, evaluate it or dispatch it to a system handler during import. This draft does not register a global file association or claim a dedicated media type.

## Existing uses

The [OCaml 5.3 compiler manual](https://ocaml.org/manual/5.3/comp.html#s:comp-overview) defines `.ml` inputs as implementation source files. GitHub Linguist lists the suffix for both [OCaml](https://github.com/github-linguist/linguist/blob/ebda35ed17a8c60935e25f0a9845507b1417e479/lib/linguist/languages.yml#L5658-L5665) and [Standard ML](https://github.com/github-linguist/linguist/blob/ebda35ed17a8c60935e25f0a9845507b1417e479/lib/linguist/languages.yml#L8042-L8048). Editors and repository browsers may therefore display a list as source code. Keep handovers outside source trees that collect `*.ml` files for compilation.

Use the full name in menus and documentation. [Open Media Library](https://openmedialibrary.com/) already uses `oml` in its software and documentation. This observation concerns possible confusion and gives no assurance of trademark availability.

## Local evidence and reproduction

On 17 December 2026 UTC, Debian 13 with shared-mime-info 2.4-5+b2 and GLib 2.84.4 returned the [glob rule](https://specifications.freedesktop.org/shared-mime-info/latest/ar01s02.html) `50:text/x-ocaml:*.ml`. [GIO](https://docs.gtk.org/gio/func.content_type_guess.html) guessed `text/plain` from the header alone and `text/x-ocaml` from the same bytes with the filename `project.ml`. The local GIO default for that type was Mousepad. These results describe one environment and a header-only probe. No application was launched and no associations were changed.

To repeat on a comparable system with PyGObject, run these read-only checks.

```sh
dpkg-query -W shared-mime-info libglib2.0-0t64
grep -F ':*.ml' /usr/share/mime/globs2 | grep -E '\.ml$'
gio mime text/x-ocaml
/usr/bin/python3 - <<'PY'
from gi.repository import Gio
for name in (None, "project.ml"):
    print(name, Gio.content_type_guess(name, b"Open Media List 0.5\n")[0])
PY
```

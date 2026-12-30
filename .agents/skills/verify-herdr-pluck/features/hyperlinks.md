# Hyperlinks

Programs can print a label that links to a URL without showing it (OSC 8), for example a rendered markdown link. Both actions hint the label and use the full URL behind it. A link that wraps over several rows gets one hint.

## Sub-features

- `link-hidden` uses the URL behind a label.
- `link-wrapped` shows one hint for a link that continues on the next row.
- `link-file` opens `file://` links with open-url, but pluck copies the visible path.

## How to get to it (user POV)

- Invoke **Pluck visible token** or **Open visible URL** while a pane shows a rendered link.

## Driving it with pluck-verify

Preconditions:

- Baseline from the [index](./README.md). The source pane is focused.

- **Hint links and plain tokens.** Run `$V seed hyperlinks.txt` and `$V invoke pluck`. `picker.txt` shows `aGE-7942`, `st passed on the`, an unhinted `first attempt` below it, `dttps://…`, `frc/main.rs`, `ga63023f`, `h ンク`, and `jrc/a.txt`.
- **Copy a hidden URL.** Run `$V select a`. `clipboard: https://linear.app/x/issue/AGE-7942/full-path?a=1#frag`.
- **Copy a path label.** Run `$V invoke pluck` and `$V select j`. `clipboard: src/a.txt`.
- **Open a wrapped link.** Run `$V invoke open-url` and `$V select s`. `opened: https://github.com/o/r/actions/runs/123?pr=1#summary`.
- **Open a file link.** Run `$V invoke open-url` and `$V select g`. `opened: file:///tmp/herdr-pluck/a.txt`.

## Gotchas

- `pane read` never shows link URLs, so `$V seed` output looks like plain text.
- If `herdr terminal session observe` fails, the picker still opens, but without links. `plugin-log.json` then says `hyperlinks unavailable`.
- A plain-text URL that the program itself breaks over two rows has no link metadata, so only its first part is matched.

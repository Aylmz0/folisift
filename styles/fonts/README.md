# Font pairing library

A pairing names the body, heading and mono families. `status` decides where the
families may come from:

- `embedded` — every family must be one of the 11 faces compiled into the
  binary (`Noto Serif`, `Inter`, `Noto Sans Mono`). This is the offline default
  and needs no font directory.
- `local` — the families are loaded from allow-listed local directories named
  by `style.font_dirs` in `guides/<slug>/config.json`. Directories resolve
  through the workspace sandbox; remote URLs, absolute paths and `..` escapes
  are rejected. A guide build fails with the missing family name when a file is
  absent.

Font binaries are never committed to this repository. Put the `.ttf`/`.otf`
files under a workspace directory such as `styles/fonts/studio/` or
`guides/<slug>/assets/fonts/` and keep the matching OFL licence next to them.
The Studio family register records versions and SHA-256 checksums in
`~/studio/library/fonts/fonts.json`; the embedded faces are listed in
`templates/fonts/README.md`. Record the checksum of any local font you add in
your guide's own notes or delivery register, never in git.

The Studio-aligned presets mirror `~/studio/docs/palettes-and-type.md`:

| Id | Heading | Body | Mono |
|---|---|---|---|
| `studio-editorial` | Instrument Serif | Inter | JetBrains Mono |
| `studio-turkish` | Fraunces | Bricolage Grotesque | JetBrains Mono |
| `studio-technical` | Space Grotesk | Inter | JetBrains Mono |
| `studio-atlas` | Fraunces | Inter | JetBrains Mono |

Turkish glyph coverage (`ğ, ş, ı, İ, ö, ü, ç`) must be checked before a local
pairing is used in a final PDF.

Math (`$...$` / `$$...$$`) additionally needs a font with a MATH table. The 11
embedded text faces have none; add a math font such as New Computer Modern
Math or DejaVu Math to one of the `style.font_dirs` directories.

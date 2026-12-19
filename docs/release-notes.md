A design can now cover the whole garment.

![One design covering six garments](https://raw.githubusercontent.com/RatnaAnimesh/platen/v0.2.0/docs/images/allover.jpg)

- **Whole garment**: a new button, and a new print method, All-over. The design leaves the print area and covers sleeves,
  cuffs, hood, pocket and back, carrying on across the seams. Works on the T-shirt, long sleeve, sweatshirt, hoodie and tote bag.
- All-over designs export one print file per piece of cloth, with the garment colour and 1.5 cm for cutting.
- “Outside the print area” offers printing all over as a second way to fix it.
- `platen mockup --all-over` does the same from the command line.
- Saving or closing in PhotoCraft or VectorCraft right after a change could leave Platen showing the unsaved version. Fixed.
- If an editor cannot show unsaved work, Platen now says so and follows your saves, instead of showing nothing.

| System | File |
| --- | --- |
| macOS 11 or later, Apple silicon and Intel | `.dmg` |
| Windows 10 or later | `windows-x86_64.zip` |
| Linux | `linux-x86_64.tar.gz` or `linux-aarch64.tar.gz` |

These builds are not signed with a paid certificate, so the system asks once whether you trust them.
[How to open Platen the first time](https://github.com/RatnaAnimesh/platen#install).
`SHA256SUMS` lists the checksum of each file.

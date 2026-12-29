What kiri takes from elsewhere without a library of its own, and what the
Linux binaries are linked with.

### GitHub Linguist

The names that a code fence may give a language are a table generated from
the `languages.yml` of [GitHub Linguist](https://github.com/github-linguist/linguist).

@include licenses/linguist.txt

### Octicons

The icons of GitHub's alerts, and the copy icon of a code block and the check
mark after a copy in reading mode, are the Octicons of GitHub
([primer/octicons](https://github.com/primer/octicons)), under the MIT License.
Their outlines were taken from the Octicons in the Nerd Fonts symbols font
that kitty bundles; the
[licence audit](https://github.com/ryanoasis/nerd-fonts/blob/-/license-audit.md)
of the Nerd Fonts project lists its Octicons as MIT.

@include licenses/octicons.txt

### Themes for code

The colours of highlighted code come from the themes that
[two-face](https://codeberg.org/CosmicHarper/two-face) packages, which takes
them from [bat](https://github.com/sharkdp/bat) and from the default themes of
[syntect](https://crates.io/crates/syntect).
kiri offers 28 of them. Each is listed here with the project it comes from
and its licence, and the licence texts follow the list.

- Base16 (`base16-ocean.dark`, `base16-ocean.light`, `base16-eighties.dark`,
  `base16-mocha.dark`): the Base16 colour schemes of Chris Kempson, as in
  [spacegray](https://github.com/kkga/spacegray) by Sublime Text Packages.
- InspiredGitHub (`InspiredGitHub`): [Seth Lopez's
  theme](https://github.com/sethlopezme/InspiredGitHub.tmtheme).
- Solarized (`Solarized (dark)`, `Solarized (light)`): by Koen Lageveen, after
  the colours of Ethan Schoonover, as in
  [braver/Solarized](https://github.com/braver/Solarized).
- 1337 Scheme (`1337`): by Mark Herpich, MIT License.
- Catppuccin (`Catppuccin Frappe`, `Catppuccin Latte`, `Catppuccin Macchiato`,
  `Catppuccin Mocha`): by Catppuccin, MIT License.
- Coldark (`Coldark-Cold`, `Coldark-Dark`): by Armand Philippot, MIT License.
- Dracula (`Dracula`): by the Dracula Theme project, MIT License.
- GitHub (`GitHub`): by Alexander Ekdahl, in
  [github-sublime-theme](https://github.com/AlexanderEkdahl/github-sublime-theme),
  under the WTFPL.
- gruvbox (`gruvbox-dark`, `gruvbox-light`): by Subhaditya Nath, MIT License.
- Monokai Extended (`Monokai Extended`, `Monokai Extended Bright`,
  `Monokai Extended Light`, `Monokai Extended Origin`): by Jon Schlinkert,
  MIT License.
- Nord (`Nord`): by Sven Greb, MIT License.
- OneHalf (`OneHalfDark`, `OneHalfLight`): by Son A. Pham, MIT License.
- Sublime Snazzy (`Sublime Snazzy`): by greggb, MIT License.
- TwoDark (`TwoDark`): by Gadzhi Kharkharov, MIT License.
- Zenburn (`zenburn`): by Colin T.A. Gray, BSD 2-Clause License.

The licence of spacegray:

@include licenses/spacegray.txt

The licence of Base16:

@include licenses/base16.txt

The licence of InspiredGitHub:

@include licenses/inspired-github.txt

The licence of braver/Solarized:

@include licenses/solarized.txt

The licence of 1337 Scheme:

@include licenses/themes-1337-scheme.txt

The licence of Catppuccin:

@include licenses/themes-catppuccin.txt

The licence of Coldark:

@include licenses/themes-coldark.txt

The licence of Dracula:

@include licenses/themes-dracula.txt

The licence of github-sublime-theme:

@include licenses/themes-github.txt

The licence of gruvbox:

@include licenses/themes-gruvbox.txt

The licence of Monokai Extended:

@include licenses/themes-monokai-extended.txt

The licence of Nord:

@include licenses/themes-nord.txt

The licence of OneHalf:

@include licenses/themes-onehalf.txt

The licence of Sublime Snazzy:

@include licenses/themes-sublime-snazzy.txt

The licence of TwoDark:

@include licenses/themes-twodark.txt

The licence of Zenburn:

@include licenses/themes-zenburn.txt

### musl libc

The Linux binaries are linked statically with [musl](https://musl.libc.org/),
whose code is then part of them. This is musl's `COPYRIGHT` file, of version
1.2.5.

@include licenses/musl.txt

### The Rust standard library

Every kiri binary holds Rust's standard library, which is under the MIT
License or the Apache License 2.0, at one's choice. The MIT License:

@include licenses/rust.txt

The standard library in turn contains a few other libraries; their licences
are in `COPYRIGHT-library.html` of the Rust distribution.

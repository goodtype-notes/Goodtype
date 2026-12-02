<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="brand/mark-dark.svg">
    <img src="brand/mark-light.svg" width="80" alt="">
  </picture>
</p>

<h1 align="center">Goodtype</h1>

<p align="center">A technical notebook for handwriting, equations and code.</p>

<p align="center"><a href="https://github.com/goodtype-notes/Goodtype/releases">Download for Windows</a> · <a href="handbook/notebooks.md">Notebook guide</a> · <a href="handbook/development.md">Build from source</a></p>

![Typing the period equation in Typst, then sketching and labelling a pendulum beside the rendered equation on the same page](handbook/media/tour.gif)

Type an equation and sketch its diagram beside it on the same page. Keep the calculation on a Jupyter page in the same notebook. Export everything to PDF with vector ink and selectable text.

Goodtype saves ordinary files on your device. Writing, typesetting and exporting work offline without an account.

**Windows 10 and 11 · Early development.** Extract the full release ZIP and open `Goodtype.exe`. The Windows package is unsigned. Keep a separate copy of important notebooks while the format evolves.

### Documentation

[Write, select and export](handbook/notebooks.md) · [Import and store notebooks](handbook/files.md) · [Build and contribute](handbook/development.md)

### Branches and releases

Contributions target `dev`. Each Windows candidate is tested before promotion to `main`. [Contributor workflow](handbook/development.md#branches-and-releases)

[Apache License 2.0](LICENSE) · [Third party notices](NOTICE)


### Developing addons locally

In Settings > Addons, enable **Developer mode** and confirm the trust disclosure.
The Addons page then offers local folder loading for catalog content, sandboxed
session and WebAssembly addons. Local packages require permission approval and
show **Unsigned**. Legacy CLI packages cannot be loaded locally. Turning the mode
off keeps local installations and approvals but disables them until it is enabled
again. See [the addon API](formats/addon-api-v0.md#local-addon-development-adr-0053-step-1).

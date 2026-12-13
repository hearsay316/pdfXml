# pdfxml

Save the annotations of a PDF into a separate file, or merge such a file back into a PDF.

For: first-time visitors.
Applies to: 0.3.0 and later.
Updated: 2026-12-13.

The Chinese README is the complete one: [README.md](https://github.com/hearsay316/pdfXml/blob/0.3.0/README.md). This page is a short summary.

## What it does

While reading a PDF you mark up the page: you highlight a sentence, add a sticky note, draw an arrow.
These marks are called **annotations**.

Annotations can be saved in a file of their own, separate from the PDF.
The format is called XFDF and the file name ends in `.xfdf`.

pdfxml does three things:

1. It writes the annotations of an XFDF file into a new PDF.
2. It merges the annotations of an XFDF file into an existing PDF. The original PDF is left untouched.
3. It reads the annotations of a PDF and saves them as an XFDF file.

pdfxml follows the behaviour of Apryse WebViewer 12.2.1.
WebViewer is a PDF viewer for web pages, made by Apryse.

![The first page of a paper with highlights, underlines, drawn lines and a few text boxes](https://github.com/hearsay316/pdfXml/blob/0.3.0/docs/images/annotated-paper.png?raw=true)

The picture shows a paper after 327 annotations were merged into it.

## Try it in three minutes

1. Install the command-line tool. Install [Rust](https://www.rust-lang.org/tools/install) first, then run:

   ```bash
   cargo install pdfxml-cli
   ```

2. Download this repository and convert one of its samples:

   ```bash
   git clone https://github.com/hearsay316/pdfXml.git
   cd pdfXml
   pdfxml -i examples/sample.xfdf -o sample.pdf
   ```

3. Open `sample.pdf`. The first page has a yellow highlight, an underline, a strike-through, a sticky-note icon, a box, a circle and a text box. The second page has an arrow, a stamp and a polygon.

Step 2 prints a few lines of logging. The output of the tool is in Chinese. The last lines look like this:

```text
注释已成功导出到: …/sample.pdf

导出摘要:
  - 注释总数: 12
```

They say that the file was exported and that it holds 12 annotations. Lines marked `WARN` are hints, not errors. The sample contains form fields, and they are not written into the PDF.

## What it can and cannot do

| It can | It cannot |
|---|---|
| Read XFDF files, including annotation files written as XML | Read formats that are not XML, such as FDF |
| Write annotations into a new PDF, or merge them into an existing PDF | Fill in PDF forms |
| Read the annotations of a PDF and save them as XFDF | Read file attachments, sounds and redactions |
| 16 annotation types: sticky notes, highlights, free text, shapes, ink, stamps, links and more | Lay out rich text: free text is drawn as plain text |

The details are in the support list, which is written in Chinese: [ANNOTATION_SUPPORT.md](https://github.com/hearsay316/pdfXml/blob/0.3.0/ANNOTATION_SUPPORT.md).

## Two packages

- **Command-line tool**: the package is `pdfxml-cli`, the command is `pdfxml`.
- **Library**: the package is `pdfxml`. Use it from your own Rust program.

To use the library, add this to `Cargo.toml`:

```toml
[dependencies]
pdfxml = "0.3.0"
```

## More documentation

The documents below are written in Chinese.

- [Quick start](https://github.com/hearsay316/pdfXml/blob/0.3.0/docs/quickstart.md)
- [Command-line manual](https://github.com/hearsay316/pdfXml/blob/0.3.0/cli/README.md)
- [Guide to the library](https://github.com/hearsay316/pdfXml/blob/0.3.0/SDK_GUIDE.md)
- [Support list](https://github.com/hearsay316/pdfXml/blob/0.3.0/ANNOTATION_SUPPORT.md)
- [Interoperability with WebViewer](https://github.com/hearsay316/pdfXml/blob/0.3.0/docs/webviewer.md)
- [Upgrading](https://github.com/hearsay316/pdfXml/blob/0.3.0/docs/upgrading.md)
- [Developer guide](https://github.com/hearsay316/pdfXml/blob/0.3.0/docs/develop.md)
- [Samples and example programs](https://github.com/hearsay316/pdfXml/blob/0.3.0/examples/README.md)
- [API documentation](https://docs.rs/pdfxml)

## Contributing

To change the code or to publish a new release, read the developer guide. It is written in Chinese: [docs/develop.md](https://github.com/hearsay316/pdfXml/blob/0.3.0/docs/develop.md).

A few stages of the WebViewer work are still open. They are listed in the follow-up plan, also in Chinese: [docs/webviewer-plan.md](https://github.com/hearsay316/pdfXml/blob/0.3.0/docs/webviewer-plan.md).

## Licence

MIT. The declaration is in the `license` field of `Cargo.toml`.

## Acknowledgements

The annotation format follows Adobe's XFDF specification. pdfxml builds on three open-source projects: `lopdf` reads and writes PDF, `quick-xml` parses XML, and `ttf-parser` reads font files.

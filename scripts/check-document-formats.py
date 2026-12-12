"""Optional desktop integration test using isolated, synthetic fixtures.

Requires Python with openpyxl, python-pptx and reportlab. Put soffice and
pdftoppm on PATH and install Tesseract with English recognition data.
"""
import os
import subprocess
import tempfile
from email.message import EmailMessage
from email.policy import SMTP
from pathlib import Path
from zipfile import ZIP_DEFLATED, ZIP_STORED, ZipFile

from openpyxl import Workbook
from pptx import Presentation
from reportlab.pdfgen import canvas


def book_and_mail(folder):
    # Store chapters out of order to catch readers that skip the EPUB spine.
    with ZipFile(folder / "sample.epub", "w", compression=ZIP_DEFLATED) as book:
        book.writestr("mimetype", "application/epub+zip", compress_type=ZIP_STORED)
        book.writestr("META-INF/container.xml", """\
<container xmlns="urn:oasis:names:tc:opendocument:xmlns:container" version="1.0">
  <rootfiles><rootfile full-path="OPS/book.opf" media-type="application/oebps-package+xml"/></rootfiles>
</container>""")
        book.writestr("OPS/book.opf", """\
<package xmlns="http://www.idpf.org/2007/opf" version="3.0">
  <manifest>
    <item id="main" href="main.xhtml" media-type="application/xhtml+xml"/>
    <item id="intro" href="intro.xhtml" media-type="application/xhtml+xml"/>
  </manifest>
  <spine><itemref idref="intro"/><itemref idref="main"/></spine>
</package>""")
        for chapter, text in [("main", "Amber <em>Lantern</em>"), ("intro", "Overview")]:
            book.writestr(f"OPS/{chapter}.xhtml",
                          f'<html xmlns="http://www.w3.org/1999/xhtml"><body><p>{text}</p></body></html>')

    message = EmailMessage(policy=SMTP)
    message["From"] = "author@example.org"
    message["Subject"] = "İstanbul"
    message.set_content("Amber Lantern", cte="base64")
    message.add_attachment("Amber Lantern", filename="ignored.txt")
    (folder / "sample.eml").write_bytes(message.as_bytes())


def generate(base, folder):
    book_and_mail(folder)
    book = Workbook()
    book.active.title = "Balance"
    book.active["AA32"] = "Amber Lantern"
    book.active["AB34"] = 12345
    book.save(folder / "sample.xlsx")

    slides = Presentation()
    slides.slides.add_slide(slides.slide_layouts[6])
    slide = slides.slides.add_slide(slides.slide_layouts[0])
    slide.shapes.title.text = "Amber Lantern"
    slides.save(folder / "sample.pptx")

    text = canvas.Canvas(str(base / "source.pdf"))
    text.setFont("Helvetica", 40)
    text.drawString(60, 490, "Amber Lantern")
    text.drawString(60, 390, "This is a project report.")
    text.save()
    subprocess.run(["pdftoppm", "-singlefile", "-png", str(base / "source.pdf"),
                    str(folder / "image")], check=True)
    pdf = canvas.Canvas(str(folder / "scan.pdf"))
    pdf.drawString(70, 650, "Overview for the team")
    pdf.showPage()
    pdf.drawImage(str(folder / "image.png"), 0, 0, width=595, height=842)
    pdf.save()
    for name, body in [("note.txt", "Amber Lantern"),
                       ("sample.rtf", r"{\rtf1\ansi Overview\par Amber \b Lantern\b0}"),
                       ("sample.html", "<h2>Amber <b>Lantern</b></h2>"),
                       ("sample.xml", "<doc>Amber Lantern</doc>")]:
        (folder / name).write_text(body, encoding="utf-8")
    for fmt, source in [("xls", "sample.xlsx"), ("ods", "sample.xlsx"),
                        ("odp", "sample.pptx"), ("odt", "note.txt"),
                        ("ppt", "sample.pptx"), ("doc", "note.txt")]:
        subprocess.run(["soffice", "-env:UserInstallation=" + (base / "profile").as_uri(),
                        "--headless", "--convert-to", fmt, source], cwd=folder, check=True)
        output = folder / Path(source).with_suffix("." + fmt)
        if not output.is_file() or not output.stat().st_size:
            raise RuntimeError(f"LibreOffice did not create {output.name}")

    with ZipFile(folder / "sample.zip", "w", compression=ZIP_DEFLATED) as archive:
        archive.write(folder / "sample.ppt", "slides/sample.ppt")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as directory:
        root = Path(directory).resolve()
        files = root / "fixtures"
        files.mkdir()
        generate(root, files)
        subprocess.run(["cargo", "test", "--release", "--locked", "--manifest-path",
                        "src-tauri/Cargo.toml", "desktop_formats", "--", "--ignored", "--nocapture"],
                       env={**os.environ, "TAPP_FIXTURES": str(files)}, check=True)

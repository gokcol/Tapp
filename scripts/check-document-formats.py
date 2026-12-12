"""Optional desktop integration test using isolated, synthetic fixtures.

Requires Python with openpyxl, python-pptx and reportlab. Put soffice and
pdftoppm on PATH and install Tesseract with English recognition data.
"""
import os
import subprocess
import tempfile
from pathlib import Path

from openpyxl import Workbook
from pptx import Presentation
from reportlab.pdfgen import canvas


def generate(base, folder):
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
                       ("sample.html", "<h2>Amber <b>Lantern</b></h2>"),
                       ("sample.xml", "<doc>Amber Lantern</doc>")]:
        (folder / name).write_text(body, encoding="utf-8")
    for fmt, source in [("xls", "sample.xlsx"), ("ods", "sample.xlsx"),
                        ("odp", "sample.pptx"), ("odt", "note.txt")]:
        subprocess.run(["soffice", "-env:UserInstallation=" + (base / "profile").as_uri(),
                        "--headless", "--convert-to", fmt, source], cwd=folder, check=True)


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as directory:
        root = Path(directory).resolve()
        files = root / "fixtures"
        files.mkdir()
        generate(root, files)
        subprocess.run(["cargo", "test", "--release", "--locked", "--manifest-path",
                        "src-tauri/Cargo.toml", "desktop_formats", "--", "--ignored", "--nocapture"],
                       env={**os.environ, "TAPP_FIXTURES": str(files)}, check=True)

#!/usr/bin/env python3
"""Isi templat Baseline.docx memakai gaya yang sudah terdefinisi.

Pemakaian:  python3 build.py isi.json Laporan.docx
"""
import json
import re
import shutil
import sys
import zipfile
from pathlib import Path

HERE = Path(__file__).resolve().parent.parent
TEMPLATE = HERE / "assets" / "Baseline.docx"
W = 9026  # lebar badan A4 dengan margin 1 inci, dalam DXA

# nomor daftar: 35 dipakai untuk daftar yang berhenti lalu mulai lagi dari 1
NUMRESTART = {35, 37}

# Istilah teknis non-KBBI dimiringkan otomatis. Daftar ada di istilah.json.
TERMS = sorted(
    (t.lower() for t in json.loads((Path(__file__).with_name("istilah.json")).read_text())),
    key=len,
    reverse=True,
)
TERM_RE = re.compile(
    r"(?<![A-Za-z0-9-])(?:" + "|".join(re.escape(t) for t in TERMS) + r")(?![A-Za-z0-9])",
    re.IGNORECASE,
)


# ----------------------------------------------------------------- ikhtisar XML
def _runs(text, auto=True):
    """Jalankan teks: *miring*, `kode`, dan istilah teknis otomatis. Bold tidak didukung."""
    out = ""
    for seg in re.split(r"(\*[^*]+\*|`[^`]+`)", text):
        if not seg:
            continue
        if seg.startswith("`"):
            out += f'<w:r><w:rPr><w:rStyle w:val="CodeChar"/></w:rPr><w:t xml:space="preserve">{esc(seg[1:-1])}</w:t></w:r>'
        elif seg.startswith("*"):
            out += f'<w:r><w:rPr><w:i/></w:rPr><w:t xml:space="preserve">{esc(seg[1:-1])}</w:t></w:r>'
        else:
            for i, part in enumerate(seg.split("\n")):
                if i:
                    out += "<w:r><w:br/></w:r>"
                if part:
                    out += _miring(part) if auto else f'<w:r><w:t xml:space="preserve">{esc(part)}</w:t></w:r>'
    return out


SEEN = set()


def _miring(text):
    """Miringkan istilah teknis pada kemunculan pertamanya saja."""
    out, last = "", 0
    for m in TERM_RE.finditer(text):
        key = m.group(0).lower()
        if key in SEEN:
            continue
        SEEN.add(key)
        if m.start() > last:
            out += f'<w:r><w:t xml:space="preserve">{esc(text[last:m.start()])}</w:t></w:r>'
        out += f'<w:r><w:rPr><w:i/></w:rPr><w:t xml:space="preserve">{esc(m.group(0))}</w:t></w:r>'
        last = m.end()
    if not out:
        return f'<w:r><w:t xml:space="preserve">{esc(text)}</w:t></w:r>'
    if last < len(text):
        out += f'<w:r><w:t xml:space="preserve">{esc(text[last:])}</w:t></w:r>'
    return out


def esc(text):
    return (str(text).replace("&", "&amp;").replace("<", "&lt;").replace(">", "&gt;"))


def para(text="", style=None, ppr=""):
    if style:
        ppr = f'<w:pStyle w:val="{style}"/>' + ppr
    auto = style not in ("Judul1", "Judul2", "Judul3", "Judul4", "Code")
    runs = _runs(text, auto) if text else ""
    if not ppr and not runs:
        return '<w:p><w:pPr><w:ind w:firstLine="0"/></w:pPr></w:p>'
    return f"<w:p><w:pPr>{ppr}</w:pPr>{runs}</w:p>"


def listing(text, num, lvl=0, restart=False):
    ppr = f'<w:numPr><w:ilvl w:val="{lvl}"/><w:numId w:val="{num}"/></w:numPr>'
    return para(text, "DaftarParagraf", ppr)


def cell(text, width, header=False):
    # header hanya dibedakan oleh pengulangan baris antarhalaman, bukan bold
    return (
        f'<w:tc><w:tcPr><w:tcW w:w="{width}" w:type="dxa"/></w:tcPr>'
        '<w:p><w:pPr><w:spacing w:before="60" w:after="60" w:line="240" w:lineRule="auto"/>'
        f'<w:ind w:firstLine="0"/><w:jc w:val="{"center" if header else "left"}"/></w:pPr>'
        f"{_runs(text, True)}</w:p></w:tc>"
    )


def gambar(path, cx, name):
    """Gambar di dalam tabel 1x1 tanpa garis, sel terpusat; cx dalam EMU."""
    cx = min(int(cx), W_CELL * 635)
    cy = int(cx * _rasio(path))
    rid = _media(path)
    n = list(MEDIA).index(str(path)) + 1
    sc = 'xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"'
    sp = 'xmlns:pic="http://schemas.openxmlformats.org/drawingml/2006/picture"'
    return (
        f'<w:tbl><w:tblPr><w:tblStyle w:val="TabelNormal"/>'
        f'<w:tblW w:w="{W}" w:type="dxa"/></w:tblPr><w:tblGrid><w:gridCol w:w="{W}"/></w:tblGrid>'
        f'<w:tr><w:tc><w:tcPr><w:tcW w:w="{W}" w:type="dxa"/></w:tcPr>'
        '<w:p><w:pPr><w:pStyle w:val="Tabel"/><w:ind w:firstLine="0"/>'
        '<w:jc w:val="center"/></w:pPr><w:r><w:drawing>'
        f'<wp:inline distT="0" distB="0" distL="0" distR="0"><wp:extent cx="{cx}" cy="{cy}"/>'
        f'<wp:docPr id="{n}" name="Gambar {n}"/>'
        f'<a:graphic {sc}><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/picture">'
        f'<pic:pic {sp}><pic:nvPicPr><pic:cNvPr id="{n}" name="Gambar {n}"/>'
        '<pic:cNvPicPr/></pic:nvPicPr><pic:blipFill>'
        f'<a:blip r:embed="{rid}"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill>'
        f'<pic:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="{cx}" cy="{cy}"/></a:xfrm>'
        '<a:prstGeom prst="rect"><a:avLst/></a:prstGeom></pic:spPr></pic:pic>'
        '</a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p></w:tc></w:tr></w:tbl>'
    )


def _rasio(path):
    """Tinggi/lebar PNG, dibaca langsung dari header IHDR."""
    head = open(path, "rb").read(24)
    w, h = int.from_bytes(head[16:20], "big"), int.from_bytes(head[20:24], "big")
    return h / w


W_CELL = W - 216  # lebar teks dikurangi margin sel kiri+kanan (108 dxa)

MEDIA = {}


def _media(path):
    """Daftarkan berkas gambar ke word/media dan kembalikan rId-nya."""
    path = str(path)
    if path not in MEDIA:
        MEDIA[path] = f"rIdImg{len(MEDIA) + 1}"
    return MEDIA[path]


def table(spec):
    widths = spec.get("widths") or [W // len(spec["rows"][0])] * len(spec["rows"][0])
    assert sum(widths) == W, f"widths harus berjumlah {W}, dapat {sum(widths)}"
    xml = (
        f'<w:tbl><w:tblPr><w:tblStyle w:val="KisiTabel"/><w:tblW w:w="{W}" w:type="dxa"/>'
        '<w:tblLook w:val="04A0" w:firstRow="1" w:lastRow="0" w:firstColumn="1" '
        'w:lastColumn="0" w:noHBand="0" w:noVBand="1"/></w:tblPr><w:tblGrid>'
        + "".join(f'<w:gridCol w:w="{w}"/>' for w in widths)
        + "</w:tblGrid>"
    )
    for i, row in enumerate(spec["rows"]):
        assert len(row) == len(widths), "jumlah sel tidak cocok dengan widths"
        trpr = "<w:trPr><w:tblHeader/></w:trPr>" if i == 0 else ""
        xml += f"<w:tr>{trpr}" + "".join(g for g in (cell(c, widths[j], i == 0) for j, c in enumerate(row))) + "</w:tr>"
    return xml + "</w:tbl>" + para()  # paragraf kosong wajib setelah tabel


# ------------------------------------------------------------------- blok isi
HEADING_KEYS = (("h1", 1), ("h2", 2), ("h3", 3), ("h4", 4))


def render(blocks):
    body, list_counter, restart_next, last_level = "", 0, False, None
    for b in blocks:
        level = next((lvl for key, lvl in HEADING_KEYS if key in b), None)
        if level is not None:
            # Jarak antar poin: turun satu tingkat (2.1 -> 2.1.1) rapat, tetapi
            # kembali ke tingkat yang sama atau lebih tinggi (2.1.1 -> 2.2) dan
            # heading setelah BAB diberi satu baris kosong.
            if last_level is not None and (level <= last_level or last_level == 1):
                body += para()
            body += para(b[f"h{level}"], f"Judul{level}")
            last_level = level
            continue
        if "p" in b:
            ppr = '<w:ind w:firstLine="0"/>' if b.get("noindent") else ""
            body += para(b["p"], b.get("style"), ppr)
        elif "ol" in b:
            if b.get("restart"):
                list_counter += 1
                restart_next = True
            num = 34 if list_counter % 2 == 0 else 35
            for item in b["ol"]:
                body += listing(item, num, restart=restart_next)
            restart_next = False
        elif "table" in b:
            spec = b["table"]
            if spec.get("caption"):
                body += para(spec["caption"], "Keterangan")
            body += table(spec)
        elif "img" in b:
            body += gambar(b["img"], int(b.get("width", 8600)) * 635, b.get("name", "")) + para()
            if b.get("caption"):
                body += para(b["caption"], "Keterangan", '<w:jc w:val="center"/>')
        elif "code" in b:
            for line in str(b["code"]).split("\n"):
                body += para(line, "Code")
        elif "quote" in b:
            body += para(b["quote"], "Kutipan")
        elif "pagebreak" in b:
            body += '<w:p><w:r><w:br w:type="page"/></w:r></w:p>'
        elif "empty" in b:
            body += para()
        else:
            raise SystemExit(f"blok tidak dikenal: {b}")
    return body


def add_restart_override(numbering, num_id, level=0):
    node = (
        f'<w:num w:numId="{num_id}"><w:abstractNumId w:val="13"/>'
        f'<w:lvlOverride w:ilvl="{level}"><w:startOverride w:val="1"/></w:lvlOverride></w:num>'
    )
    if f'w:numId="{num_id}"' not in numbering:
        numbering = numbering.replace("</w:numbering>", node + "</w:numbering>")
    return numbering


def quiet_chapter_label(numbering):
    """Buang angka otomatis level 0 (Judul1) agar tidak menempel di "BAB I".

    Templat menulis lvlText "%1." dengan suff="nothing", jadi LibreOffice/Word
    menghasilkan "1.BAB I" karena pengguna sudah mengetik "BAB I" sendiri.
    Hitungannya tetap jalan, hanya tampilannya yang dimatikan, sehingga subbab
    tetap menjadi 1.1, 1.2, dan 2.1 pada bab berikutnya.
    """
    pattern = re.compile(
        r'(<w:abstractNum [^>]*w:abstractNumId="17"[^>]*>.*?)'
        r'(<w:numFmt w:val="decimal"/><w:pStyle w:val="Judul1"/>'
        r'<w:suff w:val="nothing"/>)<w:lvlText w:val="%1\."/>',
        re.S,
    )
    return pattern.sub(lambda m: m.group(1) + m.group(2) + '<w:lvlText w:val=""/>', numbering, count=1)


def build(data, out):
    SEEN.clear()
    blocks = data.get("blocks", data) if isinstance(data, dict) else data
    with zipfile.ZipFile(TEMPLATE) as z:
        doc = z.read("word/document.xml").decode("utf8")
        numbering = quiet_chapter_label(z.read("word/numbering.xml").decode("utf8"))
        ct = z.read("[Content_Types].xml").decode("utf8")
        rels = z.read("word/_rels/document.xml.rels").decode("utf8")
        head, tail = doc.split("<w:body>", 1)
    sect = re.search(r"<w:sectPr.*?</w:sectPr>", tail, re.S).group(0)
    if isinstance(data, dict) and data.get("num_restart"):
        for nid in data["num_restart"]:
            numbering = add_restart_override(numbering, nid)
    new_doc = head + "<w:body>" + render(blocks) + sect + "</w:body></w:document>"

    # setiap gambar: satu rel image + satu Default png di content types
    if MEDIA:
        if 'Extension="png"' not in ct:
            ct = ct.replace("</Types>", '<Default Extension="png" ContentType="image/png"/></Types>')
        rels = rels.replace(
            "</Relationships>",
            "".join(
                f'<Relationship Id="rIdImg{i}" Type="http://schemas.openxmlformats.org/'
                f'officeDocument/2006/relationships/image" Target="media/image{i}.png"/>'
                for i in range(1, len(MEDIA) + 1)
            )
            + "</Relationships>",
        )

    with zipfile.ZipFile(TEMPLATE) as zin, zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as zout:
        for item in zin.infolist():
            payload = zin.read(item.filename)
            if item.filename == "word/document.xml":
                payload = new_doc.encode("utf8")
            elif item.filename == "word/numbering.xml":
                payload = numbering.encode("utf8")
            elif item.filename == "[Content_Types].xml":
                payload = ct.encode("utf8")
            elif item.filename == "word/_rels/document.xml.rels":
                payload = rels.encode("utf8")
            zout.writestr(item, payload)
        for i, path in enumerate(MEDIA, start=1):
            zout.writestr(f"word/media/image{i}.png", Path(path).read_bytes())
    return out


def main(argv):
    if argv[1:2] == ["--selftest"]:
        return selftest()
    if len(argv) != 3:
        raise SystemExit(__doc__.strip().splitlines()[-1])
    src, out = Path(argv[1]), Path(argv[2])
    data = json.loads(src.read_text("utf8"))
    build(data, out)
    print(f"wrote {out} ({out.stat().st_size} bytes) dari {TEMPLATE.name}")


def selftest():
    """Aturan jarak antarheading: turun tingkat rapat, naik/setingkat beri enter."""
    probe = [
        {"h1": "BAB I"}, {"h2": "A"}, {"p": "isi"},
        {"h3": "A.1"}, {"p": "isi"},
        {"h2": "B"}, {"p": "isi"},
        {"h3": "B.1"}, {"p": "isi"},
        {"h4": "B.1.1"}, {"p": "isi"},
        {"h2": "C"}, {"p": "isi"},
    ]
    styles = [re.search(r'pStyle w:val="([^"]+)"', p) for p in re.findall(r"<w:p\b.*?</w:p>", render(probe), re.S)]
    seq = [(m.group(1) if m else "-") for m in styles]
    want = [
        "Judul1", "-", "Judul2", "-",        # setelah BAB: satu baris kosong
        "Judul3", "-",                       # turun tingkat: rapat
        "-", "Judul2", "-",                  # naik tingkat: satu baris kosong
        "Judul3", "-", "Judul4", "-",        # turun dua kali: rapat
        "-", "Judul2", "-",                  # naik dari h4 ke h2: satu baris kosong
    ]
    assert seq == want, f"jarak antarheading salah: {seq}"
    assert quiet_chapter_label(
        '<w:abstractNum w:abstractNumId="17"><w:lvl w:ilvl="0">'
        '<w:numFmt w:val="decimal"/><w:pStyle w:val="Judul1"/>'
        '<w:suff w:val="nothing"/><w:lvlText w:val="%1."/></w:lvl></w:abstractNum>'
    ).count('<w:lvlText w:val="%1."/>') == 0, "label bab belum dimatikan"
    print("selftest: OK")
    return 0


if __name__ == "__main__":
    main(sys.argv)

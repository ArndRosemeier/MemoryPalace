"""Packs Natural Earth 1:50m land, lakes and rivers (public domain,
https://www.naturalearthdata.com, via github.com/nvkelso/natural-earth-vector)
into assets/map/world.bin for the map hall's floor (src/worldmap.rs).

    python tools/make_map.py <folder with ne_50m_land.geojson, ne_50m_lakes.geojson,
                              ne_50m_rivers_lake_centerlines.geojson>
    python tools/make_map.py <folder with the ne_10m_* files> 10m   (assets/map/world10.bin)
    python tools/make_map.py places <ne_10m_populated_places_simple.geojson>

Format (little endian): b"PMAP1", then three layers (land, lakes, rivers),
each a u32 ring count and per ring a u32 point count and that many
(f32 longitude, f32 latitude) pairs.
"""

import json
import struct
import sys
from pathlib import Path


def rings(geojson: Path, polygons: bool) -> list[list[tuple[float, float]]]:
    out = []
    for f in json.loads(geojson.read_text(encoding="utf-8"))["features"]:
        g = f["geometry"]
        if g is None:
            continue
        t, c = g["type"], g["coordinates"]
        if t == "Polygon":
            parts = c
        elif t == "MultiPolygon":
            parts = [r for p in c for r in p]
        elif t == "LineString":
            parts = [c]
        elif t == "MultiLineString":
            parts = c
        else:
            continue
        for r in parts:
            if len(r) >= (4 if polygons else 2):
                out.append([(p[0], p[1]) for p in r])
    return out


def main() -> None:
    src = Path(sys.argv[1])
    # "10m": the finer set (world10.bin) for close looks; default 1:50m (world.bin).
    res = sys.argv[2] if len(sys.argv) > 2 else "50m"
    layers = [rings(src / f"ne_{res}_land.geojson", True), rings(src / f"ne_{res}_lakes.geojson", True),
              rings(src / f"ne_{res}_rivers_lake_centerlines.geojson", False)]
    out = bytearray(b"PMAP1")
    for layer in layers:
        out += struct.pack("<I", len(layer))
        for r in layer:
            out += struct.pack("<I", len(r))
            for lon, lat in r:
                out += struct.pack("<ff", lon, lat)
    dest = Path(__file__).resolve().parents[1] / "assets" / "map" / ("world.bin" if res == "50m" else "world10.bin")
    dest.write_bytes(bytes(out))
    print(dest, len(out), "bytes,", [len(l) for l in layers], "rings")


def pack_places(geojson: Path, out: Path) -> None:
    """Packs Natural Earth 1:10m populated places (ne_10m_populated_places_simple.geojson)
    into places.bin, for naming the map hall's doors (src/places.rs).

    Format (little endian): b"PPLC1", a u32 count, then per place f32 latitude,
    f32 longitude, u8 scale rank (0 = most prominent), u32 population, u8 name
    length and the name in UTF-8.
    """
    feats = json.loads(geojson.read_text(encoding="utf-8"))["features"]
    rows = []
    for f in feats:
        p = f["properties"]
        name = (p.get("name") or "").encode("utf-8")[:255]
        if not name:
            continue
        rows.append((float(p["latitude"]), float(p["longitude"]), int(p["scalerank"]), max(0, int(p.get("pop_max") or 0)), name))
    buf = bytearray(b"PPLC1") + struct.pack("<I", len(rows))
    for la, lo, rank, pop, name in rows:
        buf += struct.pack("<ffBIB", la, lo, min(rank, 255), min(pop, 2**32 - 1), len(name)) + name
    out.write_bytes(bytes(buf))
    print(f"{out}: {len(rows)} places, {len(buf)} bytes")


if __name__ == "__main__":
    if sys.argv[1] == "places":
        pack_places(Path(sys.argv[2]), Path(__file__).resolve().parents[1] / "assets" / "map" / "places.bin")
    else:
        main()

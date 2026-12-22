"""Garden cell lists (owner task RC-17): soil and planting, never walkable.

The releases carry them in two forms. A bed list states its grid and lists its beds; the routes
rebuild reads that form. A zone list, the later one, gives each zone's cells and every key they
name; the street survey reads both."""
from dataclasses import dataclass

import rebuild_city_bank as bank
from check_city_full_release import decode, require


@dataclass(frozen=True)
class Gardens:
    """The garden cells, their beds, the proposal's retire and via cells, and the file record."""
    keys: frozenset = frozenset()
    beds: tuple = ()
    retire: tuple = ()
    via: tuple = ()
    record: dict = None


@dataclass(frozen=True)
class GardenMask:
    """Every cell the given garden lists name, and the lists' digests in order."""
    keys: frozenset = frozenset()
    digests: tuple = ()


def read_list(path):
    require(path.is_absolute(), f"absolute garden path required: {path}")
    raw = path.read_bytes()
    return raw, decode(raw)


def load_gardens(path):
    """A garden cell file on this floor's grid, origin and pitch, its keys matching its beds."""
    return bed_list(path, *read_list(path))


def bed_list(path, raw, doc):
    require(doc["grid"] == [bank.COLUMNS, bank.ROWS] and doc["origin"] == [bank.WEST, bank.NORTH]
            and doc["pitch_m"] == 1, "garden grid, origin or pitch differs from the floor")
    beds = []
    for bed in doc["beds"]:
        keys = sorted(bank.index(tuple(c)) for c in bed["cells"])
        require(sorted(bed["keys"]) == keys, f"garden bed {bed['id']}: keys differ from its cells")
        beds.append(dict(id=bed["id"], cells=len(keys), bounds=bed["bounds"],
                         depth_m=bed["depth_m"]))
    keys = frozenset(doc["exclude_keys"])
    require(keys == {k for bed in doc["beds"] for k in bed["keys"]},
            "garden exclude_keys differ from the beds")
    record = dict(path=str(path), sha256=bank.sha(raw), release=doc["release"],
                  parent_sums=doc["parent_sums"], rc11_sums=doc["rc11_sums"])
    return Gardens(keys, tuple(beds), tuple(map(tuple, doc["retire"])),
                   tuple(map(tuple, doc["via"])), record)


def zone_list_keys(doc):
    """A zone list states no grid. Its keys equal its cells' keys only on this floor's."""
    keys = frozenset(doc["exclude_keys"])
    require(keys == {bank.index(tuple(c)) for cells in doc["beds"].values() for c in cells},
            "garden exclude_keys differ from the beds")
    return keys


def listed_cells(path):
    """One list's cells and file digest, whichever form it has."""
    raw, doc = read_list(path)
    if isinstance(doc["beds"], dict):
        return zone_list_keys(doc), bank.sha(raw)
    return bed_list(path, raw, doc).keys, bank.sha(raw)


def garden_mask(paths):
    lists = [listed_cells(path) for path in paths]
    return GardenMask(frozenset().union(*(keys for keys, _ in lists)),
                      tuple(sorted({digest for _, digest in lists})))

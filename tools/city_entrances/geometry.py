"""Split static glTF triangles without remapping their surface attributes."""

from dataclasses import dataclass

import numpy as np

from cut_weigh_house_rooms import Cut, NUMBERS, WIDTHS, glb

from .survey import Model


@dataclass(frozen=True)
class Partition:
    inside: np.ndarray
    outside: np.ndarray


class Primitive:
    """Source vertex attributes plus any corners inserted on cut surfaces."""

    def __init__(self, source, order, values):
        self.source = source
        self.order = order
        self.values = values

    @property
    def positions(self):
        return self.values["POSITION"]

    def split(self, order, distance, reference):
        """Split triangles by a signed distance per vertex. Positive is outside."""
        distances = distance[order]
        positive = distances > 0
        outside = positive.all(1)
        within = ~positive.any(1)
        mixed = ~outside & ~within
        if not mixed.any():
            return Partition(order[within], order[outside]), reference
        cut = Cut.of(order[mixed], distances[mixed], len(self.positions))
        self.values = {name: cut.more(value) for name, value in self.values.items()}
        reference = cut.more(reference)
        # A corner already on the cut plane can make Cut emit a zero-area triangle.
        def pieces(base, split):
            p = reference[split]
            normal = np.cross(p[:, 1] - p[:, 0], p[:, 2] - p[:, 0])
            valid = np.sum(normal ** 2, axis=1) > 1e-22
            return np.concatenate((base, split[valid]))

        return Partition(pieces(order[within], cut.beyond), pieces(order[outside], cut.beside)), reference

    def box(self, order, reference, low, high):
        """Partition into a rectangular prism and its outside in the given coordinate frame."""
        p = reference[order]
        candidate = ((p.max(1) >= low) & (p.min(1) <= high)).all(1)
        interior = order[candidate]
        outside = [order[~candidate]]
        for axis in range(3):
            for bound, sign in ((low[axis], -1), (high[axis], 1)):
                if not len(interior):
                    break
                partition, reference = self.split(interior, sign * (reference[:, axis] - bound), reference)
                interior = partition.inside
                outside.append(partition.outside)
        return Partition(interior, np.concatenate(outside))


class Editor(Model):
    """Keep glTF hierarchy, texture references and encodings while replacing selected meshes."""

    def __init__(self, path):
        super().__init__(path)
        self.new_views = {}

    def primitive(self, source):
        values = {name: self.attribute(index) for name, index in source["attributes"].items()}
        return Primitive(source, self.indices(source), values)

    def attribute(self, index):
        accessor = self.doc["accessors"][index]
        view = self.doc["bufferViews"][accessor["bufferView"]]
        if accessor.get("sparse") or view["buffer"] != 0:
            raise ValueError(f"{self.path}: unsupported accessor {index}")
        kind = np.dtype(NUMBERS[accessor["componentType"]])
        width = WIDTHS[accessor["type"]]
        stride = view.get("byteStride", kind.itemsize * width)
        start = view.get("byteOffset", 0) + accessor.get("byteOffset", 0)
        return np.ndarray((accessor["count"], width), kind, self.body, start, (stride, kind.itemsize))

    def store(self, values, like, *, target):
        data = np.ascontiguousarray(values).tobytes()
        view = len(self.doc["bufferViews"])
        self.doc["bufferViews"].append(dict(buffer=0, byteLength=len(data), target=target))
        self.new_views[view] = data
        accessor = {k: v for k, v in like.items() if k not in ("min", "max", "byteOffset")}
        accessor.update(bufferView=view, count=len(values))
        if like["type"] == "VEC3" and target == 34962 and like.get("min") is not None:
            accessor.update(min=values.min(0).tolist(), max=values.max(0).tolist())
        self.doc["accessors"].append(accessor)
        return len(self.doc["accessors"]) - 1

    def keep(self, primitive, order, *, pivot=None):
        source = primitive.source
        used, order = np.unique(order.reshape(-1), return_inverse=True)
        attrs = {}
        for name, values in primitive.values.items():
            data = values[used]
            if name == "POSITION" and pivot is not None:
                data = (data.astype(float) - pivot).astype(values.dtype)
            like = self.doc["accessors"][source["attributes"][name]]
            attrs[name] = self.store(data, like, target=34962)
        dtype = "<u2" if used.size <= 65536 else "<u4"
        component = 5123 if dtype == "<u2" else 5125
        index = self.store(order.astype(dtype), dict(type="SCALAR", componentType=component), target=34963)
        return dict(source, attributes=attrs, indices=index)

    def bytes(self):
        """Drop only buffer views and accessors orphaned by replacing primitives."""
        doc = self.doc
        primitives = [p for m in doc["meshes"] for p in m["primitives"]]
        needed = set()
        for p in primitives:
            needed.update(p["attributes"].values())
            if "indices" in p:
                needed.add(p["indices"])
        numbers = {i: k for k, i in enumerate(sorted(needed))}
        accessors = [doc["accessors"][i] for i in sorted(needed)]
        for p in primitives:
            p["attributes"] = {name: numbers[i] for name, i in p["attributes"].items()}
            if "indices" in p:
                p["indices"] = numbers[p["indices"]]
        images = [image for image in doc.get("images", []) if "bufferView" in image]
        holders = accessors + images
        used_views = sorted({holder["bufferView"] for holder in holders})
        body = bytearray()
        views = []
        for i in used_views:
            view = doc["bufferViews"][i].copy()
            body.extend(bytes(-len(body) % 4))
            offset = view.get("byteOffset", 0)
            view["byteOffset"] = len(body)
            body.extend(self.new_views[i] if i in self.new_views else self.body[offset:offset + view["byteLength"]])
            views.append(view)
        remap = {i: k for k, i in enumerate(used_views)}
        for holder in holders:
            holder["bufferView"] = remap[holder["bufferView"]]
        doc.update(accessors=accessors, bufferViews=views, buffers=[dict(byteLength=len(body))])
        return glb(doc, bytes(body))

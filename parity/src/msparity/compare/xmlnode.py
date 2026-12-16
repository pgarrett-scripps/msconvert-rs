"""A small normalised XML node model plus streaming helpers shared by the mzML and mzXML comparators."""

from __future__ import annotations

import gzip
from dataclasses import dataclass, field
from pathlib import Path

from .common import METADATA_PRECISION, Normaliser, Report, pwiz_values_equal, values_equal


def local(tag) -> str:
    if not isinstance(tag, str):
        return ""
    return tag.rsplit("}", 1)[-1]


def open_stream(path: Path):
    path = Path(path)
    if path.suffix == ".gz":
        return gzip.open(path, "rb")
    return open(path, "rb")


@dataclass
class Node:
    tag: str
    attrs: dict
    cv: list = field(default_factory=list)  # (accession, value, unitAccession, name, unitName)
    user: list = field(default_factory=list)  # (name, value, type, unitAccession, unitName)
    children: list = field(default_factory=list)
    text: str | None = None


def to_node(elem, groups: dict | None = None, skip_children=()) -> Node:
    """Convert an lxml element to a Node. referenceableParamGroupRef children are expanded in place
    using `groups` (id -> (cv, user)) when given."""
    node = Node(tag=local(elem.tag), attrs={k: v for k, v in elem.attrib.items()})
    for child in elem:
        tag = local(child.tag)
        if not tag:
            continue
        if tag == "cvParam":
            node.cv.append(
                (
                    child.get("accession", ""),
                    child.get("value", ""),
                    child.get("unitAccession"),
                    child.get("name", ""),
                    child.get("unitName"),
                )
            )
        elif tag == "userParam":
            node.user.append(
                (
                    child.get("name", ""),
                    child.get("value", ""),
                    child.get("type"),
                    child.get("unitAccession"),
                    child.get("unitName"),
                )
            )
        elif tag == "referenceableParamGroupRef" and groups is not None:
            ref = child.get("ref")
            if ref in groups:
                cv, user = groups[ref]
                node.cv.extend(cv)
                node.user.extend(user)
            else:
                node.children.append(to_node(child, groups))
        elif tag in skip_children:
            continue
        else:
            node.children.append(to_node(child, groups))
    if len(elem) == 0 and elem.text is not None and elem.text.strip():
        node.text = elem.text.strip()
    return node


def release(elem) -> None:
    """Free an element handled during iterparse (and any earlier siblings)."""
    elem.clear()
    parent = elem.getparent()
    if parent is not None:
        while elem.getprevious() is not None:
            del parent[0]


def fmt_cv(p) -> str:
    acc, value, unit, name, unit_name = p
    s = f"{acc} {name}"
    if value != "":
        s += f" = {value!r}"
    if unit:
        s += f" [{unit} {unit_name or ''}]".rstrip()
    return s


def fmt_user(p) -> str:
    name, value, typ, unit, _ = p
    s = f"{name!r} = {value!r}"
    if typ:
        s += f" type={typ}"
    if unit:
        s += f" [{unit}]"
    return s


class NodeComparer:
    """Compares Nodes like msc-diff strict mode: attributes exact (numeric-tolerant where `numeric_attrs`),
    cvParams and userParams by position, values with strict relative tolerance METADATA_PRECISION (1e-6),
    children by position. `diag_precision` is only used for the pwiz-sigfig diagnostic note."""

    IGNORED_ATTRS = {"encodedLength", "compressedLen"}

    def __init__(
        self,
        report: Report,
        diag_precision: float,
        normaliser: Normaliser,
        numeric_attrs: bool = False,
        location_attrs=(("sourceFile", "location"),),
    ):
        self.rep = report
        self.precision = METADATA_PRECISION
        self.diag_precision = diag_precision
        self.norm = normaliser
        self.numeric_attrs = numeric_attrs
        self.location_attrs = set(location_attrs)
        self.special = {}  # tag -> callable(a, b, path) handling the node's content instead of children

    def _diag(self, va: str, vb: str) -> str:
        return " [pwiz Diff sigfig verdict: equal]" if pwiz_values_equal(va, vb, self.diag_precision) else ""

    def attrs(self, a: Node, b: Node, path: str) -> None:
        keys = list(a.attrs) + [k for k in b.attrs if k not in a.attrs]
        for k in keys:
            if k in self.IGNORED_ATTRS:
                continue
            va, vb = a.attrs.get(k), b.attrs.get(k)
            if va is None or vb is None:
                self.rep.add(f"{path}/@{local(k)}", "attribute missing" if vb is None else "extra attribute", va, vb)
                continue
            if (a.tag, local(k)) in self.location_attrs:
                va, vb = self.norm.location(va), self.norm.location(vb)
            if va == vb:
                continue
            if self.numeric_attrs and values_equal(va, vb, self.precision):
                continue
            self.rep.add(f"{path}/@{local(k)}", "attribute value differs" + self._diag(va, vb), va, vb)

    def params(self, a: Node, b: Node, path: str) -> None:
        for i in range(max(len(a.cv), len(b.cv))):
            pa = a.cv[i] if i < len(a.cv) else None
            pb = b.cv[i] if i < len(b.cv) else None
            ref = pa or pb
            where = f"{path}/cvParam[{i} {ref[0]} {ref[3]}]"
            if pb is None:
                self.rep.add(where, "cvParam missing in candidate", fmt_cv(pa), None)
            elif pa is None:
                self.rep.add(where, "extra cvParam in candidate", None, fmt_cv(pb))
            elif pa[0] != pb[0]:
                self.rep.add(where, "different cvParam at this position", fmt_cv(pa), fmt_cv(pb))
            elif pa[2] != pb[2] or not values_equal(pa[1], pb[1], self.precision):
                self.rep.add(where, "cvParam value or unit differs" + self._diag(pa[1], pb[1]), fmt_cv(pa), fmt_cv(pb))
            elif pa[3] != pb[3] or (pa[4] or "") != (pb[4] or ""):
                self.rep.add(where, "cvParam name or unitName differs", fmt_cv(pa), fmt_cv(pb))
        for i in range(max(len(a.user), len(b.user))):
            pa = a.user[i] if i < len(a.user) else None
            pb = b.user[i] if i < len(b.user) else None
            where = f"{path}/userParam[{i} {(pa or pb)[0]}]"
            if pb is None:
                self.rep.add(where, "userParam missing in candidate", fmt_user(pa), None)
            elif pa is None:
                self.rep.add(where, "extra userParam in candidate", None, fmt_user(pb))
            elif pa[0] != pb[0] or pa[2] != pb[2] or pa[3] != pb[3] or not values_equal(pa[1], pb[1], self.precision):
                self.rep.add(where, "userParam differs", fmt_user(pa), fmt_user(pb))

    def node(self, a: Node, b: Node, path: str) -> None:
        if a.tag != b.tag:
            self.rep.add(path, "element differs", a.tag, b.tag)
            return
        self.attrs(a, b, path)
        self.params(a, b, path)
        handler = self.special.get(a.tag)
        if handler is not None:
            handler(a, b, path)
            return
        if (a.text or "") != (b.text or ""):
            if not (self.numeric_attrs and values_equal(a.text or "", b.text or "", self.precision)):
                self.rep.add(f"{path}/text()", "text differs", a.text, b.text)
        self.children(a.children, b.children, path)

    def children(self, ca: list, cb: list, path: str) -> None:
        ta, tb = [c.tag for c in ca], [c.tag for c in cb]
        if ta != tb:
            self.rep.add(path, "child elements differ", ",".join(ta), ",".join(tb))
        # by position; the path index is the occurrence of that tag
        seen: dict = {}
        for x, y in zip(ca, cb):
            k = seen.get(x.tag, 0)
            seen[x.tag] = k + 1
            self.node(x, y, f"{path}/{x.tag}[{k}]")


def guard_truncation(events):
    """Turn a parse error at the end of a truncated file (msconvert crashed mid-write) into a final
    ('truncated', message) event, so two equally truncated outputs can be compared up to that point."""
    from lxml import etree

    try:
        yield from events
    except (etree.XMLSyntaxError, EOFError) as exc:
        yield "truncated", str(exc)

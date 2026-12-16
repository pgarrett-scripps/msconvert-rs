"""A small normalised XML node model plus streaming helpers shared by the mzML and mzXML comparators."""

from __future__ import annotations

import gzip
from dataclasses import dataclass, field
from pathlib import Path

from .common import Normaliser, Report, values_equal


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
    """Compares Nodes the way pwiz Diff compares ParamContainers: params are multisets (order is a tier-B
    concern), values use pwiz value semantics; attributes and child structure are exact."""

    IGNORED_ATTRS = {"encodedLength", "compressedLen"}

    def __init__(
        self,
        report: Report,
        precision: float,
        normaliser: Normaliser,
        numeric_attrs: bool = False,
        location_attrs=(("sourceFile", "location"),),
    ):
        self.rep = report
        self.precision = precision
        self.norm = normaliser
        self.numeric_attrs = numeric_attrs
        self.location_attrs = set(location_attrs)
        self.special = {}  # tag -> callable(a, b, path) handling the node's content instead of children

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
            self.rep.add(f"{path}/@{local(k)}", "attribute value differs", va, vb)

    def params(self, a: Node, b: Node, path: str) -> None:
        unused = list(range(len(b.cv)))
        for pa in a.cv:
            match = None
            for j in unused:
                pb = b.cv[j]
                if pb[0] == pa[0] and pb[2] == pa[2] and values_equal(pa[1], pb[1], self.precision):
                    match = j
                    break
            where = f"{path}/cvParam[{pa[0]} {pa[3]}]"
            if match is None:
                same = [j for j in unused if b.cv[j][0] == pa[0]]
                if same:
                    unused.remove(same[0])
                    self.rep.add(where, "cvParam value or unit differs", fmt_cv(pa), fmt_cv(b.cv[same[0]]))
                else:
                    self.rep.add(where, "cvParam missing in candidate", fmt_cv(pa), None)
                continue
            unused.remove(match)
            pb = b.cv[match]
            if pa[3] != pb[3] or (pa[4] or "") != (pb[4] or ""):
                self.rep.add(where, "cvParam name or unitName differs", fmt_cv(pa), fmt_cv(pb))
        for j in unused:
            self.rep.add(
                f"{path}/cvParam[{b.cv[j][0]} {b.cv[j][3]}]", "extra cvParam in candidate", None, fmt_cv(b.cv[j])
            )
        unused = list(range(len(b.user)))
        for pa in a.user:
            match = next((j for j in unused if b.user[j][:4] == pa[:4]), None)
            where = f"{path}/userParam[{pa[0]}]"
            if match is None:
                same = [j for j in unused if b.user[j][0] == pa[0]]
                if same:
                    unused.remove(same[0])
                    self.rep.add(where, "userParam differs", fmt_user(pa), fmt_user(b.user[same[0]]))
                else:
                    self.rep.add(where, "userParam missing in candidate", fmt_user(pa), None)
                continue
            unused.remove(match)
        for j in unused:
            self.rep.add(f"{path}/userParam[{b.user[j][0]}]", "extra userParam in candidate", None, fmt_user(b.user[j]))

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
        # compare the k-th occurrence of each tag on both sides
        seen_a: dict = {}
        by_tag_b: dict = {}
        for c in cb:
            by_tag_b.setdefault(c.tag, []).append(c)
        for c in ca:
            k = seen_a.get(c.tag, 0)
            seen_a[c.tag] = k + 1
            others = by_tag_b.get(c.tag, [])
            if k < len(others):
                self.node(c, others[k], f"{path}/{c.tag}[{k}]")


def guard_truncation(events):
    """Turn a parse error at the end of a truncated file (msconvert crashed mid-write) into a final
    ('truncated', message) event, so two equally truncated outputs can be compared up to that point."""
    from lxml import etree

    try:
        yield from events
    except (etree.XMLSyntaxError, EOFError) as exc:
        yield "truncated", str(exc)

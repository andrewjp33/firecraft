// Smart Polygon (FireCraft). Fireworks CS runs this when a control point is dragged. Everything is
// in the shape's own coordinates: Fireworks applies its matrix before and after.
// radius0: the corners' distance from the center; radius1: the hole's (0: none); nodes: sides,
// 3 to 25; sides: how many are drawn; rotation: degrees of the first corner, clockwise from up.
// Control points: 0 the center, 1 the hole's first corner, 2 the first corner, 3 and 4 the
// sides' and the sections' sliders, at the polygon's left and right.
// Fireworks CS6 drops a mouse drag (not a scripted one) when something throws after this has done
// its work (measured, 2026-12-21; the cause wasn't found): the catch keeps the drag.
try {
(function () {
  var elem = smartShape.elem, data = elem.customData, handles = elem.controlPoints;
  function value(key) { return parseFloat(data[key]); }
  function count(key) { return parseInt(data[key]); }
  var c = { x: handles[0].x, y: handles[0].y };
  function round(v) { return Math.floor(v + 0.5); }
  function clamp(v, a, b) { return Math.max(a, Math.min(b, v)); }
  function corner(far, i, n) {
    var a = (value("rotation") + i * 360 / n) * Math.PI / 180;
    return [c.x + far * Math.sin(a), c.y - far * Math.cos(a)];
  }
  function set(nodes, i, p) {
    var q = nodes[i]; q.x = p[0]; q.y = p[1]; q.predX = p[0]; q.predY = p[1]; q.succX = p[0]; q.succY = p[1];
  }
  function draw() {
    var r = value("radius0"), inner = value("radius1"), n = count("nodes"), s = count("sides"), i;
    var split = data["split"] == "true" || data["split"] === true;
    if (split) {
      // A path per drawn section: two corners and the center twice (or the hole's corners).
      var pieces = Math.min(s, n);
      elem.elements.length = pieces;
      for (i = 0; i < pieces; i++) {
        var cs = elem.elements[i].contours, q = inner > 0 ? [corner(inner, i + 1, n), corner(inner, i, n)] : [[c.x, c.y], [c.x, c.y]];
        cs.length = 1;
        cs[0].isClosed = true;
        cs[0].nodes.length = 4;
        set(cs[0].nodes, 0, corner(r, i, n)); set(cs[0].nodes, 1, corner(r, i + 1, n)); set(cs[0].nodes, 2, q[0]); set(cs[0].nodes, 3, q[1]);
      }
    } else elem.elements.length = 1;
    var contours = elem.elements[0].contours, list = [];
    if (s >= n) {
      for (i = 0; i < n; i++) list.push(corner(r, i, n));
    } else {
      for (i = 0; i <= s; i++) list.push(corner(r, i, n));
      if (inner > 0) { for (i = s; i >= 0; i--) list.push(corner(inner, i, n)); } else list.push([c.x, c.y]);
    }
    if (!split) {
      contours.length = s >= n && inner > 0 ? 2 : 1;
      contours[0].isClosed = true;
      contours[0].nodes.length = list.length;
      for (i = 0; i < list.length; i++) set(contours[0].nodes, i, list[i]);
    }
    if (!split && s >= n && inner > 0) {
      contours[1].isClosed = true;
      contours[1].nodes.length = n;
      for (i = 0; i < n; i++) set(contours[1].nodes, i, corner(inner, n - 1 - i, n));
    }
    var hole = inner > 0 ? corner(inner, 0, n) : [c.x, c.y], first = corner(r, 0, n);
    handles[1].x = hole[0]; handles[1].y = hole[1];
    handles[2].x = first[0]; handles[2].y = first[1];
    handles[3].x = c.x - r; handles[4].x = c.x + r;
    handles[3].name = split ? "split" : "single";
    handles[4].name = n + "," + s;
    handles[3].toolTip = "Sides: " + n;
    handles[4].toolTip = "Sections: " + s;
  }
  function drag(i, p) {
    var r = value("radius0"), dx = p.x - c.x, dy = p.y - c.y, far = Math.sqrt(dx * dx + dy * dy);
    var n = count("nodes"), s = count("sides"), bottom = c.y + r;
    if (i == 0) data["radius1"] = Math.min(far + 1, r);
    if (i == 1 && value("radius1") > 0) data["radius1"] = Math.min(far, r);
    if (i == 2) {
      // Alt: turned only.
      var big = smartShape.altOptKeyDown ? r : Math.max(far, 1);
      data["radius1"] = value("radius1") * big / r;
      data["radius0"] = big;
      var turn = Math.atan2(dx, -dy) * 180 / Math.PI;
      data["rotation"] = turn < 0 ? turn + 360 : turn;
      bottom = c.y + big;
      handles[3].y = clamp(bottom - round(2 * big * (n - 3) / 22), c.y - big, c.y + big);
      handles[4].y = clamp(bottom - round(2 * big * (s - 1) / (n - 1)), c.y - big, c.y + big);
    }
    if (i == 3) {
      handles[3].y = clamp(p.y, c.y - r, c.y + r);
      n = clamp(round(3 + 22 * (bottom - handles[3].y) / (2 * r)), 3, 25);
      data["nodes"] = n;
      // Alt splits it into a piece per side; without, it's whole.
      data["split"] = smartShape.altOptKeyDown ? "true" : "false";
    }
    if (i == 4) handles[4].y = clamp(p.y, c.y - r, c.y + r);
    // The sections where their control point is, counted in the sides there are now.
    if (i == 3 || i == 4) data["sides"] = clamp(round((bottom - handles[4].y) / (2 * r / (n - 1))) + 1, 1, n);
  }
  switch (smartShape.operation) {
    case "BeginDragControlPoint":
      // Fireworks CS6 fails drags sent while dragging (with the mouse, all of them): only the end
      // counts.
      smartShape.getsDragEvents = false;
      break;
    case "DragControlPoint":
      drag(smartShape.currentControlPointIndex, smartShape.currentMousePos);
      draw();
      break;
    case "EndDragControlPoint":
      // A click on the center fills the hole in again.
      var p = smartShape.currentMousePos, down = smartShape.mouseDownPos;
      if (smartShape.currentControlPointIndex == 0 && p.x == down.x && p.y == down.y) data["radius1"] = 0;
      else drag(smartShape.currentControlPointIndex, p);
      draw();
      break;
    case "RedrawSmartShape":
      draw();
      break;
  }
})();
} catch (e) {}

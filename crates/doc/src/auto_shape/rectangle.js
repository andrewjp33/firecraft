// Rounded, Beveled and Chamfer Rectangle (FireCraft). Fireworks CS runs this when a control point
// is dragged or clicked. Everything is in the shape's own coordinates: Fireworks applies its
// matrix before and after.
// width, height; corner0..3: each corner's size, clockwise from the top left; locked: the corners
// change together. A corner's type is its control point's name: 0 beveled, 1 rounded, 2 chamfered.
(function () {
  var elem = smartShape.elem, data = elem.customData, handles = elem.controlPoints, k = 0.5522847498307936;
  function value(key) { return parseFloat(data[key]); }
  var w = value("width"), h = value("height"), x = handles[4].x - w - 10, y = handles[4].y - h - 10;
  var locked = data["locked"] != "false" && data["locked"] !== false;
  function draw() {
    w = value("width"); h = value("height");
    var most = Math.max(0, Math.min(w, h)) / 2, nodes = elem.elements[0].contours[0].nodes, i;
    var x1 = x + w, y1 = y + h;
    nodes.length = 8;
    for (i = 0; i < 4; i++) {
      var r = Math.max(0, Math.min(most, value("corner" + i))), c, a, b;
      if (i == 0) { c = [x, y]; a = [x, y + r]; b = [x + r, y]; }
      if (i == 1) { c = [x1, y]; a = [x1 - r, y]; b = [x1, y + r]; }
      if (i == 2) { c = [x1, y1]; a = [x1, y1 - r]; b = [x1 - r, y1]; }
      if (i == 3) { c = [x, y1]; a = [x + r, y1]; b = [x, y1 - r]; }
      var type = parseInt(handles[i].name), t = null;
      if (type == 1) t = c;
      if (type == 2) t = [a[0] + b[0] - c[0], a[1] + b[1] - c[1]];
      var n = nodes[2 * i], m = nodes[2 * i + 1];
      n.x = a[0]; n.y = a[1]; n.predX = a[0]; n.predY = a[1];
      n.succX = t ? a[0] + (t[0] - a[0]) * k : a[0]; n.succY = t ? a[1] + (t[1] - a[1]) * k : a[1];
      m.x = b[0]; m.y = b[1]; m.succX = b[0]; m.succY = b[1];
      m.predX = t ? b[0] + (t[0] - b[0]) * k : b[0]; m.predY = t ? b[1] + (t[1] - b[1]) * k : b[1];
    }
    var s = [value("corner0"), value("corner1"), value("corner2"), value("corner3")];
    var at = [[x + s[0], y], [x1 - s[1], y], [x1 - s[2], y1], [x + s[3], y1], [x1 + 10, y1 + 10]];
    for (i = 0; i < 5; i++) { handles[i].x = at[i][0]; handles[i].y = at[i][1]; }
  }
  // Alt: this corner only (the corners stay locked).
  function corners(i, set) {
    var alone = smartShape.altOptKeyDown || !locked;
    for (var j = 0; j < 4; j++) if (!alone || j == i) set(j);
  }
  function drag(i, p) {
    if (i < 4) {
      var along = i == 0 || i == 3 ? p.x - x : x + w - p.x, most = Math.max(0, Math.min(w, h)) / 2;
      var by = along - value("corner" + i);
      // Every corner by as much (unequal corners stay unequal); alone, this one to the pointer.
      corners(i, function (j) { data["corner" + j] = Math.max(0, Math.min(most, value("corner" + j) + by)); });
    }
    if (i == 4) {
      data["width"] = Math.max(1, p.x - x - 10);
      data["height"] = Math.max(1, p.y - y - 10);
    }
  }
  function click(i) {
    if (i > 3) return;
    var next = "" + (parseInt(handles[i].name) + 1) % 3;
    corners(i, function (j) { handles[j].name = next; });
  }
  var i = smartShape.currentControlPointIndex, p = smartShape.currentMousePos, down = smartShape.mouseDownPos;
  switch (smartShape.operation) {
    case "BeginDragControlPoint":
      smartShape.getsDragEvents = true;
      break;
    case "DragControlPoint":
      drag(i, p);
      draw();
      break;
    case "EndDragControlPoint":
      // A corner not moved along its side is clicked.
      if (p.x == down.x && (i < 4 || p.y == down.y)) click(i); else drag(i, p);
      draw();
      break;
    case "RedrawSmartShape":
      draw();
      break;
  }
})();

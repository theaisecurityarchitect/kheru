// Puts the slide pictures of a directory side by side on one sheet, to
// look at a whole deck at once.
// Usage: osascript -l JavaScript tools/sheet.js dir out.png [columns] [width of one slide] [first] [last]
ObjC.import('AppKit');
function run(argv) {
  const dir = argv[0], out = argv[1];
  const cols = Number(argv[2] || 3), w = Number(argv[3] || 640);
  const first = Number(argv[4] || 1), last = Number(argv[5] || 9999);
  const all = ObjC.deepUnwrap($.NSFileManager.defaultManager.contentsOfDirectoryAtPathError(dir, null));
  const names = all.filter(n => /^slide-\d+\.png$/.test(n)).sort()
    .filter(n => { const i = Number(n.slice(6, -4)); return i >= first && i <= last; });
  if (names.length === 0) throw new Error('no slides in ' + dir);
  const images = names.map(n => $.NSImage.alloc.initWithContentsOfFile(dir + '/' + n));
  const size = images[0].size;
  const h = Math.round(w * size.height / size.width), gap = 8;
  const rows = Math.ceil(images.length / cols);
  const W = cols * w + (cols + 1) * gap, H = rows * h + (rows + 1) * gap;
  const sheet = $.NSImage.alloc.initWithSize($.NSMakeSize(W, H));
  sheet.lockFocus;
  $.NSColor.grayColor.setFill;
  $.NSRectFill($.NSMakeRect(0, 0, W, H));
  images.forEach((image, i) => {
    const c = i % cols, r = Math.floor(i / cols);
    image.drawInRectFromRectOperationFraction(
      $.NSMakeRect(gap + c * (w + gap), H - (r + 1) * (h + gap), w, h),
      $.NSZeroRect, $.NSCompositingOperationSourceOver, 1.0);
  });
  sheet.unlockFocus;
  const rep = $.NSBitmapImageRep.imageRepWithData(sheet.TIFFRepresentation);
  rep.representationUsingTypeProperties($.NSBitmapImageFileTypePNG, $()).writeToFileAtomically(out, true);
  return names.length + ' slides';
}

// Splits a PDF into one PNG per page with macOS' own PDFKit.
// Usage: osascript -l JavaScript tools/pdf-pages.js in.pdf outdir [width]
ObjC.import('PDFKit');
ObjC.import('AppKit');
function run(argv) {
  const doc = $.PDFDocument.alloc.initWithURL($.NSURL.fileURLWithPath(argv[0]));
  if (doc.isNil()) throw new Error('not a PDF: ' + argv[0]);
  const width = Number(argv[2] || 1280);
  for (let i = 0; i < doc.pageCount; i++) {
    const page = doc.pageAtIndex(i);
    const box = page.boundsForBox($.kPDFDisplayBoxMediaBox);
    const size = $.NSMakeSize(width, Math.round(width * box.size.height / box.size.width));
    const image = page.thumbnailOfSizeForBox(size, $.kPDFDisplayBoxMediaBox);
    const rep = $.NSBitmapImageRep.imageRepWithData(image.TIFFRepresentation);
    const png = rep.representationUsingTypeProperties($.NSBitmapImageFileTypePNG, $());
    const name = argv[1] + '/slide-' + String(i + 1).padStart(2, '0') + '.png';
    png.writeToFileAtomically(name, true);
  }
  return doc.pageCount + ' pages';
}

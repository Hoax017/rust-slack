// Cuts the coloured symbol out of the logo (dropping the grey background and the
// wordmark) and centres it on a white macOS-style rounded square.
// Usage: swift make_icon.swift <logo.png> <out.png>
import AppKit

let args = CommandLine.arguments
let logo = NSImage(contentsOfFile: args[1])!.cgImage(forProposedRect: nil, context: nil, hints: nil)!
// The symbol sits in the left third of the picture.
let w = logo.width * 37 / 100, h = logo.height
let space = CGColorSpaceCreateDeviceRGB()
var px = [UInt8](repeating: 0, count: w * h * 4)
let ctx = CGContext(data: &px, width: w, height: h, bitsPerComponent: 8, bytesPerRow: w * 4,
                    space: space, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
ctx.draw(logo, in: CGRect(x: 0, y: 0, width: logo.width, height: h))

var minX = w, minY = h, maxX = 0, maxY = 0
for y in 0..<h {
    for x in 0..<w {
        let i = (y * w + x) * 4
        let r = Double(px[i]), g = Double(px[i + 1]), b = Double(px[i + 2])
        let chroma = max(r, g, b) - min(r, g, b)
        // Saturated pixels belong to the symbol; the ramp softens the edges.
        let alpha = min(1, max(0, (chroma - 60) / 60))
        px[i] = UInt8(r * alpha); px[i + 1] = UInt8(g * alpha); px[i + 2] = UInt8(b * alpha)
        px[i + 3] = UInt8(255 * alpha)
        if alpha > 0.9 { minX = min(minX, x); maxX = max(maxX, x); minY = min(minY, y); maxY = max(maxY, y) }
    }
}
let symbol = ctx.makeImage()!.cropping(to: CGRect(x: minX, y: minY, width: maxX - minX + 1, height: maxY - minY + 1))!

let out = CGContext(data: nil, width: 1024, height: 1024, bitsPerComponent: 8, bytesPerRow: 0,
                    space: space, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
out.setFillColor(CGColor(red: 1, green: 1, blue: 1, alpha: 1))
out.addPath(CGPath(roundedRect: CGRect(x: 100, y: 100, width: 824, height: 824),
                   cornerWidth: 185, cornerHeight: 185, transform: nil))
out.fillPath()
let side = 640.0
let scale = side / Double(max(symbol.width, symbol.height))
let sw = Double(symbol.width) * scale, sh = Double(symbol.height) * scale
out.interpolationQuality = .high
out.draw(symbol, in: CGRect(x: (1024 - sw) / 2, y: (1024 - sh) / 2, width: sw, height: sh))
let rep = NSBitmapImageRep(cgImage: out.makeImage()!)
try! rep.representation(using: .png, properties: [:])!.write(to: URL(fileURLWithPath: args[2]))

// Draws the installer background (660x460 pt, at 2x): wordmark on top and an
// arrow in the logo's colours between the two icons.
// Usage: swift make_dmg_bg.swift <logo.png> <out.png>
import AppKit

let args = CommandLine.arguments
let logo = NSImage(contentsOfFile: args[1])!.cgImage(forProposedRect: nil, context: nil, hints: nil)!
let width = 660.0, height = 460.0
let space = CGColorSpaceCreateDeviceRGB()
let ctx = CGContext(data: nil, width: Int(width) * 2, height: Int(height) * 2, bitsPerComponent: 8,
                    bytesPerRow: 0, space: space, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
ctx.scaleBy(x: 2, y: 2)
ctx.setFillColor(CGColor(red: 1, green: 1, blue: 1, alpha: 1))
ctx.fill(CGRect(x: 0, y: 0, width: width, height: height))
ctx.interpolationQuality = .high

// Trim the empty margins around the wordmark.
let crop = logo.cropping(to: CGRect(x: 180, y: 370, width: 2360, height: 780))!
let lw = 480.0, lh = lw * 780 / 2360
ctx.draw(crop, in: CGRect(x: (width - lw) / 2, y: height - 40 - lh, width: lw, height: lh))

// Core Graphics has its origin at the bottom: icons are centred 320 pt from the top.
let y = height - 320
let arrow = CGMutablePath()
arrow.move(to: CGPoint(x: 264, y: y))
arrow.addLine(to: CGPoint(x: 392, y: y))
arrow.move(to: CGPoint(x: 368, y: y + 24))
arrow.addLine(to: CGPoint(x: 394, y: y))
arrow.addLine(to: CGPoint(x: 368, y: y - 24))
ctx.addPath(arrow)
ctx.setLineWidth(12)
ctx.setLineCap(.round)
ctx.setLineJoin(.round)
ctx.replacePathWithStrokedPath()
ctx.clip()
let colours = [(54, 192, 239), (45, 178, 122), (236, 176, 46), (224, 30, 90)].map {
    CGColor(red: Double($0.0) / 255, green: Double($0.1) / 255, blue: Double($0.2) / 255, alpha: 1)
}
let gradient = CGGradient(colorsSpace: space, colors: colours as CFArray, locations: [0, 0.35, 0.65, 1])!
ctx.drawLinearGradient(gradient, start: CGPoint(x: 258, y: y), end: CGPoint(x: 402, y: y), options: [])

let rep = NSBitmapImageRep(cgImage: ctx.makeImage()!)
rep.size = NSSize(width: width, height: height) // 144 dpi, so Finder shows it sharp
try! rep.representation(using: .png, properties: [:])!.write(to: URL(fileURLWithPath: args[2]))

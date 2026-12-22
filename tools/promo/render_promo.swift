import AppKit
import CoreGraphics
import Foundation

// ============================================================================
// fast_slack — Studio 1080p60 Promo Video Renderer (macOS CoreGraphics + AppKit)
// Pipes raw 1920x1080 BGRA frames to stdout for lossless piping into ffmpeg.
// ============================================================================

let W = 1920
let H = 1080
let FPS = 60.0
let DURATION = 22.0
let TOTAL_FRAMES = Int(DURATION * FPS)

// Read live Stream WSS latency from env (measured against fast-slack-rust-dev)
let LIVE_WSS_MS = ProcessInfo.processInfo.environment["LIVE_WSS_MS"] ?? "148"

// MARK: - Math & Easing Helpers
@inline(__always) func clamp(_ x: Double, _ lo: Double = 0.0, _ hi: Double = 1.0) -> Double {
    return min(hi, max(lo, x))
}
@inline(__always) func lerp(_ a: Double, _ b: Double, _ t: Double) -> Double {
    return a + (b - a) * t
}
@inline(__always) func progress(_ t: Double, _ start: Double, _ end: Double) -> Double {
    return clamp((t - start) / max(0.0001, end - start))
}
@inline(__always) func easeOutCubic(_ x: Double) -> Double {
    let t = clamp(x); let u = 1.0 - t; return 1.0 - u * u * u
}
@inline(__always) func easeInOutCubic(_ x: Double) -> Double {
    let t = clamp(x)
    return t < 0.5 ? 4 * t * t * t : 1 - pow(-2 * t + 2, 3) / 2
}
@inline(__always) func easeOutBack(_ x: Double) -> Double {
    let t = clamp(x)
    let c1 = 1.35
    let c3 = c1 + 1.0
    return 1.0 + c3 * pow(t - 1.0, 3) + c1 * pow(t - 1.0, 2)
}

func hex(_ rgb: UInt32, _ a: CGFloat = 1.0) -> NSColor {
    let r = CGFloat((rgb >> 16) & 0xFF) / 255.0
    let g = CGFloat((rgb >> 8) & 0xFF) / 255.0
    let b = CGFloat(rgb & 0xFF) / 255.0
    return NSColor(srgbRed: r, green: g, blue: b, alpha: a)
}

// Coordinate helper: top-left origin (y down) -> CG bottom-left origin (y up)
@inline(__always) func flipRect(_ x: Double, _ y: Double, _ w: Double, _ h: Double) -> CGRect {
    return CGRect(x: x, y: Double(H) - y - h, width: w, height: h)
}
@inline(__always) func flipPoint(_ x: Double, _ y: Double) -> CGPoint {
    return CGPoint(x: x, y: Double(H) - y)
}

func fillRounded(_ ctx: CGContext, _ x: Double, _ y: Double, _ w: Double, _ h: Double, _ r: Double, _ color: NSColor) {
    let rect = flipRect(x, y, w, h)
    let path = CGPath(roundedRect: rect, cornerWidth: CGFloat(r), cornerHeight: CGFloat(r), transform: nil)
    ctx.setFillColor(color.cgColor)
    ctx.addPath(path)
    ctx.fillPath()
}

func strokeRounded(_ ctx: CGContext, _ x: Double, _ y: Double, _ w: Double, _ h: Double, _ r: Double, _ lw: Double, _ color: NSColor) {
    let rect = flipRect(x, y, w, h)
    let path = CGPath(roundedRect: rect, cornerWidth: CGFloat(r), cornerHeight: CGFloat(r), transform: nil)
    ctx.setStrokeColor(color.cgColor)
    ctx.setLineWidth(CGFloat(lw))
    ctx.addPath(path)
    ctx.strokePath()
}

func drawText(
    _ str: String,
    _ x: Double,
    _ y: Double,
    size: CGFloat,
    weight: NSFont.Weight = .regular,
    color: NSColor = .white,
    mono: Bool = false,
    maxWidth: Double = 0,
    align: NSTextAlignment = .left
) {
    let font = mono
        ? NSFont.monospacedSystemFont(ofSize: size, weight: weight)
        : NSFont.systemFont(ofSize: size, weight: weight)
    let style = NSMutableParagraphStyle()
    style.alignment = align
    style.lineBreakMode = .byWordWrapping
    let attrs: [NSAttributedString.Key: Any] = [
        .font: font,
        .foregroundColor: color,
        .paragraphStyle: style,
    ]
    let ns = NSAttributedString(string: str, attributes: attrs)
    if maxWidth > 0 {
        let h = max(Double(size) * 3.8, 120.0)
        ns.draw(in: flipRect(x, y, maxWidth, h))
    } else {
        let sz = ns.size()
        let drawX: Double
        switch align {
        case .center: drawX = x - Double(sz.width) / 2.0
        case .right: drawX = x - Double(sz.width)
        default: drawX = x
        }
        ns.draw(at: CGPoint(x: drawX, y: Double(H) - y - Double(sz.height)))
    }
}

func drawShadowBox(_ ctx: CGContext, _ x: Double, _ y: Double, _ w: Double, _ h: Double, _ r: Double, _ fill: NSColor, blur: CGFloat = 32, alpha: CGFloat = 0.55) {
    ctx.saveGState()
    ctx.setShadow(offset: CGSize(width: 0, height: -14), blur: blur, color: NSColor(white: 0, alpha: alpha).cgColor)
    fillRounded(ctx, x, y, w, h, r, fill)
    ctx.restoreGState()
}

// MARK: - Custom fast_slack App Icon (Aubergine squircle + Slack hash + Rust lightning)
func drawFastSlackIcon(_ ctx: CGContext, _ cx: Double, _ cy: Double, _ size: Double) {
    let x = cx - size / 2.0
    let y = cy - size / 2.0
    let r = size * 0.22

    ctx.saveGState()
    let rect = flipRect(x, y, size, size)
    let path = CGPath(roundedRect: rect, cornerWidth: CGFloat(r), cornerHeight: CGFloat(r), transform: nil)
    ctx.addPath(path)
    ctx.clip()

    // Gradient background: rich Slack Aubergine -> Deep Plum
    let colors = [hex(0x611F69).cgColor, hex(0x2B0930).cgColor] as CFArray
    let grad = CGGradient(colorsSpace: CGColorSpaceCreateDeviceRGB(), colors: colors, locations: [0, 1])!
    ctx.drawLinearGradient(
        grad,
        start: CGPoint(x: rect.minX, y: rect.maxY),
        end: CGPoint(x: rect.maxX, y: rect.minY),
        options: []
    )

    // 4-color Slack-inspired geometric pills behind lightning bolt
    let u = size / 100.0
    fillRounded(ctx, x + 21*u, y + 34*u, 22*u, 11*u, 5.5*u, hex(0x36C5F0))
    fillRounded(ctx, x + 57*u, y + 34*u, 22*u, 11*u, 5.5*u, hex(0x2EB67D))
    fillRounded(ctx, x + 21*u, y + 55*u, 22*u, 11*u, 5.5*u, hex(0xE01E5A))
    fillRounded(ctx, x + 57*u, y + 55*u, 22*u, 11*u, 5.5*u, hex(0xECB22E))

    // Blazing Rust-orange / white lightning bolt down center
    let bolt = CGMutablePath()
    bolt.move(to: flipPoint(x + 56*u, y + 14*u))
    bolt.addLine(to: flipPoint(x + 33*u, y + 53*u))
    bolt.addLine(to: flipPoint(x + 49*u, y + 53*u))
    bolt.addLine(to: flipPoint(x + 44*u, y + 86*u))
    bolt.addLine(to: flipPoint(x + 69*u, y + 46*u))
    bolt.addLine(to: flipPoint(x + 52*u, y + 46*u))
    bolt.closeSubpath()

    ctx.setShadow(offset: .zero, blur: CGFloat(8*u), color: hex(0xF97316, 0.9).cgColor)
    ctx.setFillColor(hex(0xFFF7ED).cgColor)
    ctx.addPath(bolt)
    ctx.fillPath()
    ctx.restoreGState()

    strokeRounded(ctx, x, y, size, size, r, 1.5, hex(0xFFFFFF, 0.25))
}

func drawDockAppIcon(_ ctx: CGContext, _ cx: Double, _ cy: Double, _ size: Double, _ bg: UInt32, _ label: String) {
    let x = cx - size / 2.0
    let y = cy - size / 2.0
    fillRounded(ctx, x, y, size, size, size * 0.22, hex(bg))
    strokeRounded(ctx, x, y, size, size, size * 0.22, 1.0, hex(0xFFFFFF, 0.16))
    drawText(label, cx, cy - size * 0.23, size: CGFloat(size * 0.42), weight: .bold, color: .white, align: .center)
}

// MARK: - macOS Desktop Wallpaper + Menu Bar + Dock
func drawDesktopBackground(_ ctx: CGContext) {
    let rect = CGRect(x: 0, y: 0, width: W, height: H)
    let cs = CGColorSpaceCreateDeviceRGB()
    let bgGrad = CGGradient(
        colorsSpace: cs,
        colors: [hex(0x13091F).cgColor, hex(0x0A1022).cgColor, hex(0x090A12).cgColor] as CFArray,
        locations: [0.0, 0.55, 1.0]
    )!
    ctx.drawLinearGradient(bgGrad, start: CGPoint(x: 0, y: H), end: CGPoint(x: W, y: 0), options: [])

    // Subtle atmospheric radial blooms (Aubergine + Cyan Stream accent)
    let g1 = CGGradient(colorsSpace: cs, colors: [hex(0x611F69, 0.36).cgColor, hex(0x611F69, 0.0).cgColor] as CFArray, locations: [0, 1])!
    ctx.drawRadialGradient(g1, startCenter: flipPoint(420, 260), startRadius: 0, endCenter: flipPoint(420, 260), endRadius: 680, options: [])

    let g2 = CGGradient(colorsSpace: cs, colors: [hex(0x005FFF, 0.24).cgColor, hex(0x005FFF, 0.0).cgColor] as CFArray, locations: [0, 1])!
    ctx.drawRadialGradient(g2, startCenter: flipPoint(1520, 740), startRadius: 0, endCenter: flipPoint(1520, 740), endRadius: 650, options: [])

    let g3 = CGGradient(colorsSpace: cs, colors: [hex(0x2BAC76, 0.14).cgColor, hex(0x2BAC76, 0.0).cgColor] as CFArray, locations: [0, 1])!
    ctx.drawRadialGradient(g3, startCenter: flipPoint(980, 920), startRadius: 0, endCenter: flipPoint(980, 920), endRadius: 520, options: [])

    _ = rect
}

func drawMacMenuBar(_ ctx: CGContext, activeApp: String) {
    fillRounded(ctx, 0, 0, Double(W), 32, 0, hex(0x0B0B10, 0.72))
    drawText("", 22, 6, size: 17, weight: .bold, color: hex(0xFFFFFF, 0.92))
    drawText(activeApp, 54, 7, size: 14, weight: .bold, color: hex(0xFFFFFF, 0.95))
    drawText("File    Edit    View    Window    Help", 156, 7, size: 14, weight: .regular, color: hex(0xFFFFFF, 0.72))
    drawText("Apple M4 Pro · 120Hz ProMotion   Mon 5:20 PM", Double(W) - 24, 7, size: 13.5, weight: .medium, color: hex(0xFFFFFF, 0.85), align: .right)
}

func drawMacDock(_ ctx: CGContext, iconScale: Double, iconBounceY: Double, runningDot: Bool, hoverTooltip: Double, clickRipple: Double) {
    let dockW = 540.0
    let dockH = 84.0
    let dockX = (Double(W) - dockW) / 2.0
    let dockY = Double(H) - dockH - 18.0

    drawShadowBox(ctx, dockX, dockY, dockW, dockH, 24, hex(0x201D2A, 0.76), blur: 24, alpha: 0.5)
    strokeRounded(ctx, dockX, dockY, dockW, dockH, 24, 1.2, hex(0xFFFFFF, 0.18))

    let cy = dockY + dockH / 2.0
    let centers = [dockX + 68, dockX + 150, dockX + 232, dockX + 322, dockX + 408, dockX + 480]

    drawDockAppIcon(ctx, centers[0], cy, 56, 0x1D78F2, "F")
    drawDockAppIcon(ctx, centers[1], cy, 56, 0x18181B, ">_")
    drawDockAppIcon(ctx, centers[2], cy, 56, 0x2F3136, "S")

    // Divider line
    fillRounded(ctx, dockX + 275, dockY + 18, 1.5, dockH - 36, 1, hex(0xFFFFFF, 0.2))

    // Hero fast_slack icon!
    let heroX = centers[3]
    let heroY = cy - iconBounceY
    let heroSize = 58.0 * iconScale

    if clickRipple > 0.01 && clickRipple < 0.99 {
        let rad = 34.0 + clickRipple * 52.0
        let a = CGFloat((1.0 - clickRipple) * 0.85)
        strokeRounded(ctx, heroX - rad, heroY - rad, rad * 2, rad * 2, rad, 3.0, hex(0xF97316, a))
    }

    drawFastSlackIcon(ctx, heroX, heroY, heroSize)

    if runningDot {
        fillRounded(ctx, heroX - 3, dockY + dockH - 9, 6, 6, 3, hex(0xFFFFFF, 0.92))
    }

    if hoverTooltip > 0.01 {
        let tw = 210.0
        let th = 32.0
        let tx = heroX - tw / 2.0
        let ty = dockY - th - 16.0 - (iconScale - 1.0) * 18.0
        fillRounded(ctx, tx, ty, tw, th, 8, hex(0x1E1B28, CGFloat(0.95 * hoverTooltip)))
        strokeRounded(ctx, tx, ty, tw, th, 8, 1, hex(0xFFFFFF, CGFloat(0.22 * hoverTooltip)))
        drawText("fast_slack · Native Rust", heroX, ty + 7, size: 13.5, weight: .semibold, color: hex(0xFFFFFF, CGFloat(hoverTooltip)), align: .center)
    }

    drawDockAppIcon(ctx, centers[4], cy, 56, 0x0E7490, "Z")
    drawDockAppIcon(ctx, centers[5], cy, 56, 0x3F3F46, "⚙")
}

// MARK: - Monochrome Vector Icon Helpers (Matches Slack IA4 slack-icons-v2 / fast_slack SVGs)
func drawMonoIcon(_ ctx: CGContext, _ name: String, _ cx: Double, _ cy: Double, _ sz: Double, _ color: NSColor) {
    ctx.saveGState()
    ctx.setStrokeColor(color.cgColor)
    ctx.setFillColor(color.cgColor)
    ctx.setLineWidth(CGFloat(max(1.3, sz * 0.105)))
    ctx.setLineCap(.round)
    ctx.setLineJoin(.round)
    let r = sz / 2.0
    switch name {
    case "search":
        let cr = r * 0.62
        let c = flipPoint(cx - r * 0.15, cy - r * 0.15)
        ctx.addEllipse(in: CGRect(x: c.x - CGFloat(cr), y: c.y - CGFloat(cr), width: CGFloat(cr * 2), height: CGFloat(cr * 2)))
        ctx.strokePath()
        ctx.move(to: flipPoint(cx + r * 0.30, cy + r * 0.30))
        ctx.addLine(to: flipPoint(cx + r * 0.80, cy + r * 0.80))
        ctx.strokePath()
    case "home":
        ctx.move(to: flipPoint(cx - r * 0.82, cy - r * 0.05))
        ctx.addLine(to: flipPoint(cx, cy - r * 0.78))
        ctx.addLine(to: flipPoint(cx + r * 0.82, cy - r * 0.05))
        ctx.strokePath()
        ctx.move(to: flipPoint(cx - r * 0.58, cy - r * 0.15))
        ctx.addLine(to: flipPoint(cx - r * 0.58, cy + r * 0.75))
        ctx.addLine(to: flipPoint(cx + r * 0.58, cy + r * 0.75))
        ctx.addLine(to: flipPoint(cx + r * 0.58, cy - r * 0.15))
        ctx.strokePath()
    case "dms":
        let rect = flipRect(cx - r * 0.78, cy - r * 0.68, sz * 0.78, sz * 0.64)
        let p = CGPath(roundedRect: rect, cornerWidth: CGFloat(r * 0.32), cornerHeight: CGFloat(r * 0.32), transform: nil)
        ctx.addPath(p)
        ctx.fillPath()
        ctx.move(to: flipPoint(cx - r * 0.35, cy + r * 0.52))
        ctx.addLine(to: flipPoint(cx - r * 0.68, cy + r * 0.82))
        ctx.addLine(to: flipPoint(cx - r * 0.05, cy + r * 0.55))
        ctx.fillPath()
    case "bell":
        ctx.move(to: flipPoint(cx - r * 0.68, cy + r * 0.45))
        ctx.addLine(to: flipPoint(cx + r * 0.68, cy + r * 0.45))
        ctx.strokePath()
        let arcRect = flipRect(cx - r * 0.50, cy - r * 0.65, sz * 0.50, sz * 0.55)
        ctx.addPath(CGPath(roundedRect: arcRect, cornerWidth: CGFloat(r * 0.48), cornerHeight: CGFloat(r * 0.48), transform: nil))
        ctx.strokePath()
        ctx.addEllipse(in: flipRect(cx - r * 0.15, cy + r * 0.58, r * 0.30, r * 0.24))
        ctx.fillPath()
    case "canvas":
        let rect = flipRect(cx - r * 0.62, cy - r * 0.78, sz * 0.62, sz * 0.78)
        ctx.addPath(CGPath(roundedRect: rect, cornerWidth: 2.5, cornerHeight: 2.5, transform: nil))
        ctx.strokePath()
        ctx.move(to: flipPoint(cx - r * 0.32, cy - r * 0.15)); ctx.addLine(to: flipPoint(cx + r * 0.32, cy - r * 0.15))
        ctx.move(to: flipPoint(cx - r * 0.32, cy + r * 0.22)); ctx.addLine(to: flipPoint(cx + r * 0.16, cy + r * 0.22))
        ctx.strokePath()
    case "more":
        for dx in [-r * 0.52, 0.0, r * 0.52] {
            ctx.addEllipse(in: flipRect(cx + dx - 1.8, cy - 1.8, 3.6, 3.6))
        }
        ctx.fillPath()
    case "headphones":
        ctx.addArc(center: flipPoint(cx, cy + r * 0.08), radius: CGFloat(r * 0.68), startAngle: 0, endAngle: .pi, clockwise: false)
        ctx.strokePath()
        fillRounded(ctx, cx - r * 0.82, cy + r * 0.05, r * 0.36, r * 0.65, 2.5, color)
        fillRounded(ctx, cx + r * 0.46, cy + r * 0.05, r * 0.36, r * 0.65, 2.5, color)
    case "lock":
        let body = flipRect(cx - r * 0.55, cy - r * 0.05, sz * 0.55, sz * 0.44)
        ctx.addPath(CGPath(roundedRect: body, cornerWidth: 2, cornerHeight: 2, transform: nil))
        ctx.strokePath()
        ctx.addArc(center: flipPoint(cx, cy - r * 0.08), radius: CGFloat(r * 0.32), startAngle: 0, endAngle: .pi, clockwise: false)
        ctx.strokePath()
    case "clock":
        ctx.addEllipse(in: flipRect(cx - r * 0.72, cy - r * 0.72, sz * 0.72, sz * 0.72))
        ctx.strokePath()
        ctx.move(to: flipPoint(cx, cy - r * 0.38)); ctx.addLine(to: flipPoint(cx, cy)); ctx.addLine(to: flipPoint(cx + r * 0.30, cy + r * 0.18))
        ctx.strokePath()
    case "send":
        let p = CGMutablePath()
        p.move(to: flipPoint(cx - r * 0.72, cy - r * 0.62))
        p.addLine(to: flipPoint(cx + r * 0.80, cy))
        p.addLine(to: flipPoint(cx - r * 0.72, cy + r * 0.62))
        p.addLine(to: flipPoint(cx - r * 0.42, cy))
        p.closeSubpath()
        ctx.addPath(p)
        ctx.fillPath()
    default:
        break
    }
    ctx.restoreGState()
}

// MARK: - Authentic fast_slack Window Renderer (Matches GPUI 0.2.2 IA4 implementation!)
struct DemoMessage {
    let author: String
    let initials: String
    let color: UInt32
    let time: String
    let text: String
    let reactions: [(String, Int, Bool)]
    let highlight: Double
}

struct WindowSpec {
    let x: Double
    let y: Double
    let w: Double
    let h: Double
    let profileHandle: String
    let profileInitials: String
    let profileColor: UInt32
    let dmPeerName: String
    let dmPeerInitials: String
    let dmPeerColor: UInt32
    let messages: [DemoMessage]
    let typingLabel: String
    let composerText: String
    let composerFocused: Bool
    let sendFlash: Double
    let showCanvas: Bool
    let compact: Bool
    let scale: Double
    let alpha: Double
}

func drawSlackWindow(_ ctx: CGContext, _ spec: WindowSpec, _ t: Double) {
    guard spec.alpha > 0.01 else { return }

    ctx.saveGState()
    ctx.setAlpha(CGFloat(spec.alpha))

    // Apply launch scale around window center
    let midX = spec.x + spec.w / 2.0
    let midY = Double(H) - (spec.y + spec.h / 2.0)
    if abs(spec.scale - 1.0) > 0.001 {
        ctx.translateBy(x: CGFloat(midX), y: CGFloat(midY))
        ctx.scaleBy(x: CGFloat(spec.scale), y: CGFloat(spec.scale))
        ctx.translateBy(x: CGFloat(-midX), y: CGFloat(-midY))
    }

    let x = spec.x, y = spec.y, w = spec.w, h = spec.h

    // Outer window shadow + Slack IA4 Deep Aubergine frame (#200D22)
    drawShadowBox(ctx, x, y, w, h, 14, hex(0x200D22), blur: 36, alpha: 0.65)

    // Clip to rounded window
    let winPath = CGPath(roundedRect: flipRect(x, y, w, h), cornerWidth: 14, cornerHeight: 14, transform: nil)
    ctx.addPath(winPath)
    ctx.clip()

    fillRounded(ctx, x, y, w, h, 14, hex(0x200D22))

    // --- 1. TOP BAR (40px, Slack IA4 layout) ---
    let topH = 40.0
    // Traffic lights (exact Slack 4.53 position {14, 11})
    fillRounded(ctx, x + 14, y + 14, 12, 12, 6, hex(0xFF5F56))
    fillRounded(ctx, x + 34, y + 14, 12, 12, 6, hex(0xFFBD2E))
    fillRounded(ctx, x + 54, y + 14, 12, 12, 6, hex(0x27C93F))

    // Search bar (centered responsive IA4 style: text left, monochrome magnifier right)
    let searchW = spec.compact ? min(320.0, w * 0.40) : 520.0
    let searchX = x + (w - searchW) / 2.0
    // History arrows + clock immediately to left of search bar (matching Slack Desktop)
    drawText("←   →", searchX - 78, y + 11, size: 13.5, weight: .medium, color: hex(0xFFFFFF, 0.72))
    drawMonoIcon(ctx, "clock", searchX - 18, y + 20, 14, hex(0xFFFFFF, 0.72))

    fillRounded(ctx, searchX, y + 6, searchW, 28, 6, hex(0xFFFFFF, 0.16))
    strokeRounded(ctx, searchX, y + 6, searchW, 28, 6, 1, hex(0xFFFFFF, 0.10))
    drawText("Search Stream HQ", searchX + 12, y + 12, size: 12.5, weight: .regular, color: hex(0xFFFFFF, 0.86))
    drawMonoIcon(ctx, "search", searchX + searchW - 18, y + 20, 14, hex(0xFFFFFF, 0.82))

    // Clean subtle right status cluster: live WSS dot + Help `?`
    let helpX = x + w - 26
    drawText("?", helpX, y + 11, size: 14, weight: .semibold, color: hex(0xFFFFFF, 0.72), align: .center)
    fillRounded(ctx, helpX - 30, y + 16, 8, 8, 4, hex(0x2BAC76))

    // --- 2. FAR-LEFT WORKSPACE + APP SWITCHER RAIL (70px, unified #200D22) ---
    let railW = spec.compact ? 60.0 : 70.0
    let bodyY = y + topH
    let bodyH = h - topH
    fillRounded(ctx, x, bodyY, railW, bodyH, 0, hex(0x200D22))

    let rx = x + railW / 2.0
    // Workspace switcher icon "SH" (subtle border when closed)
    fillRounded(ctx, rx - 18, bodyY + 10, 36, 36, 8, hex(0x4A154B))
    strokeRounded(ctx, rx - 18, bodyY + 10, 36, 36, 8, 1, hex(0xFFFFFF, 0.22))
    drawText("SH", rx, bodyY + 19, size: 13.5, weight: .bold, color: .white, align: .center)

    // IA4 Monochrome Vector Rail tabs
    let railItems: [(String, String, Bool)] = [
        ("home", "Home", false),
        ("dms", "DMs", true),
        ("bell", "Activity", false),
        ("canvas", "Files", false),
        ("more", "More", false),
    ]
    for (idx, item) in railItems.enumerated() {
        let iy = bodyY + 62 + Double(idx) * 58
        if item.2 {
            fillRounded(ctx, rx - 18, iy, 36, 36, 8, hex(0xFFFFFF, 0.20))
        }
        drawMonoIcon(ctx, item.0, rx, iy + 18, 18, hex(0xFFFFFF, item.2 ? 1.0 : 0.72))
        drawText(item.1, rx, iy + 39, size: 10.5, weight: item.2 ? .bold : .regular, color: hex(0xFFFFFF, item.2 ? 0.98 : 0.72), align: .center)
    }

    // Bottom circular + & user avatar + green presence dot
    let avY = y + h - 50
    fillRounded(ctx, rx - 17, avY - 48, 34, 34, 17, hex(0xFFFFFF, 0.12))
    drawText("+", rx, avY - 43, size: 19, weight: .regular, color: hex(0xFFFFFF, 0.9), align: .center)

    fillRounded(ctx, rx - 18, avY, 36, 36, 8, hex(spec.profileColor))
    drawText(spec.profileInitials, rx, avY + 10, size: 12.5, weight: .bold, color: .white, align: .center)
    fillRounded(ctx, rx + 9, avY + 26, 12, 12, 6, hex(0x2BAC76))
    strokeRounded(ctx, rx + 9, avY + 26, 12, 12, 6, 2, hex(0x200D22))

    // --- 3. INNER ROUNDED CONTAINER ---
    let innerX = x + railW
    let innerY = bodyY
    let innerW = w - railW - 6
    let innerH = bodyH - 6

    ctx.saveGState()
    let innerPath = CGPath(roundedRect: flipRect(innerX, innerY, innerW, innerH), cornerWidth: 10, cornerHeight: 10, transform: nil)
    ctx.addPath(innerPath)
    ctx.clip()

    // --- 3A. CONVERSATION SIDEBAR (Slack IA4 plum-dark #19101C, tight 28px rows, #532756 active pill) ---
    let sideW = spec.compact ? 204.0 : 254.0
    fillRounded(ctx, innerX, innerY, sideW, innerH, 0, hex(0x19101C))
    fillRounded(ctx, innerX + sideW - 1, innerY, 1, innerH, 0, hex(0xFFFFFF, 0.08))

    // Workspace header (49px, 17px Bold)
    drawText("Stream HQ ▾", innerX + 16, innerY + 13, size: 16.5, weight: .bold, color: .white)
    fillRounded(ctx, innerX + sideW - 38, innerY + 10, 28, 28, 6, hex(0xFFFFFF, 0.08))
    drawText("✎", innerX + sideW - 24, innerY + 15, size: 13, color: hex(0xD5C7D7), align: .center)
    fillRounded(ctx, innerX, innerY + 49, sideW, 1, 0, hex(0xFFFFFF, 0.08))

    var sy = innerY + 58
    for (icon, title) in [("dms", "Threads"), ("headphones", "Huddles"), ("canvas", "Canvases")] {
        drawMonoIcon(ctx, icon, innerX + 22, sy + 9, 13, hex(0xA38FA6))
        drawText(title, innerX + 36, sy + 1, size: 13.5, color: hex(0xD5C7D7))
        sy += 27
    }

    sy += 8
    drawText("▾  Channels", innerX + 14, sy, size: 12.5, weight: .medium, color: hex(0xA38FA6))
    sy += 24
    for (isPriv, chName) in [(false, "general"), (false, "engineering"), (false, "design"), (false, "random"), (true, "exec-sync"), (true, "project-nitro")] {
        if isPriv {
            drawMonoIcon(ctx, "lock", innerX + 22, sy + 9, 12, hex(0xA38FA6))
        } else {
            drawText("#", innerX + 18, sy, size: 14, weight: .medium, color: hex(0xA38FA6))
        }
        drawText(chName, innerX + 36, sy + 1, size: 13.5, color: hex(0xD5C7D7))
        sy += 26
    }

    sy += 10
    drawText("▾  Direct messages", innerX + 14, sy, size: 12.5, weight: .medium, color: hex(0xA38FA6))
    sy += 24

    // Active DM row (Slack IA4 Aubergine plum active pill #532756!)
    fillRounded(ctx, innerX + 8, sy - 4, sideW - 16, 28, 6, hex(0x532756))
    fillRounded(ctx, innerX + 15, sy, 20, 20, 4, hex(spec.dmPeerColor))
    drawText(spec.dmPeerInitials, innerX + 25, sy + 4, size: 9.5, weight: .bold, color: .white, align: .center)
    fillRounded(ctx, innerX + 30, sy + 14, 7, 7, 3.5, hex(0x2BAC76))
    drawText(spec.dmPeerName, innerX + 42, sy + 1.5, size: 13.5, weight: .semibold, color: .white)
    sy += 29

    let otherDms: [(String, String, UInt32, Bool)] = [
        ("Claire Okafor", "CO", 0x2BAC76, true),
        ("David Park", "DP", 0xE01E5A, false),
        ("Elena, Marcus", "EM", 0xECB22E, true),
    ]
    for dm in otherDms {
        fillRounded(ctx, innerX + 15, sy, 20, 20, 4, hex(dm.2))
        drawText(dm.1, innerX + 25, sy + 4, size: 9.5, weight: .bold, color: .white, align: .center)
        if dm.3 {
            fillRounded(ctx, innerX + 30, sy + 14, 7, 7, 3.5, hex(0x2BAC76))
        } else {
            // Hollow Slack offline ring!
            fillRounded(ctx, innerX + 30, sy + 14, 7, 7, 3.5, hex(0x19101C))
            strokeRounded(ctx, innerX + 30, sy + 14, 7, 7, 3.5, 1.2, hex(0xA38FA6))
        }
        drawText(dm.0, innerX + 42, sy + 1.5, size: 13.5, color: hex(0xD5C7D7))
        sy += 27
    }

    // Sleek dark-surface Slack Huddle footer card
    let hudY = innerY + innerH - 64
    fillRounded(ctx, innerX + 10, hudY, sideW - 20, 52, 8, hex(0x222529))
    strokeRounded(ctx, innerX + 10, hudY, sideW - 20, 52, 8, 1, hex(0x383A3F))
    fillRounded(ctx, innerX + 18, hudY + 12, 28, 28, 6, hex(0x2BAC76, 0.20))
    drawMonoIcon(ctx, "headphones", innerX + 32, hudY + 26, 15, hex(0x2BAC76))
    drawText("Huddles Ready", innerX + 54, hudY + 10, size: 12, weight: .bold, color: .white)
    drawText("Stream Video SFU", innerX + 54, hudY + 28, size: 10.5, color: hex(0x2BAC76))

    // --- 3B. MAIN MESSAGE STAGE ---
    let canvasW = spec.showCanvas ? 286.0 : 0.0
    let stageX = innerX + sideW
    let stageW = innerW - sideW - canvasW
    fillRounded(ctx, stageX, innerY, stageW, innerH, 0, hex(0x1A1D21))

    // Channel / DM Header (49px)
    fillRounded(ctx, stageX + 18, innerY + 12, 24, 24, 5, hex(spec.dmPeerColor))
    drawText(spec.dmPeerInitials, stageX + 30, innerY + 17, size: 10.5, weight: .bold, color: .white, align: .center)
    fillRounded(ctx, stageX + 36, innerY + 29, 8, 8, 4, hex(0x2BAC76))
    drawText(spec.dmPeerName, stageX + 50, innerY + 13, size: 16.5, weight: .bold, color: hex(0xECECED))

    // Header right pills: Overlapping member avatars + Split [Huddle | ▾] pill
    let hdBtnW = 94.0
    let hdBtnX = stageX + stageW - hdBtnW - 16
    fillRounded(ctx, hdBtnX, innerY + 11, hdBtnW, 27, 6, hex(0x1A1D21))
    strokeRounded(ctx, hdBtnX, innerY + 11, hdBtnW, 27, 6, 1, hex(0x383A3F))
    drawMonoIcon(ctx, "headphones", hdBtnX + 16, innerY + 24.5, 13, hex(0xABABAD))
    drawText("Huddle", hdBtnX + 28, innerY + 16.5, size: 12, weight: .semibold, color: hex(0xD1D2D3))
    fillRounded(ctx, hdBtnX + 74, innerY + 16, 1, 17, 0, hex(0x383A3F))
    drawText("▾", hdBtnX + 84, innerY + 17, size: 10.5, color: hex(0xABABAD), align: .center)

    // Overlapping avatar stack pill
    let memW = 54.0
    let memX = hdBtnX - memW - 8
    strokeRounded(ctx, memX, innerY + 11, memW, 27, 6, 1, hex(0x383A3F))
    fillRounded(ctx, memX + 6, innerY + 15, 19, 19, 4, hex(0x4A154B))
    fillRounded(ctx, memX + 19, innerY + 15, 19, 19, 4, hex(0x1264A3))
    strokeRounded(ctx, memX + 19, innerY + 15, 19, 19, 4, 1, hex(0x1A1D21))
    drawText("2", memX + 43, innerY + 16.5, size: 12, weight: .medium, color: hex(0xABABAD))

    // Signature Slack IA4 36px Channel Tabs Bar (Messages | Canvas | Files | +)
    let tabY = innerY + 49
    fillRounded(ctx, stageX, tabY + 35, stageW, 1, 0, hex(0x2B2D31))
    drawMonoIcon(ctx, "dms", stageX + 26, tabY + 18, 13, hex(0xECECED))
    drawText("Messages", stageX + 38, tabY + 10, size: 12.5, weight: .semibold, color: hex(0xECECED))
    fillRounded(ctx, stageX + 18, tabY + 33, 82, 2.5, 1, hex(0x1D9BD1))

    drawMonoIcon(ctx, "canvas", stageX + 122, tabY + 18, 13, spec.showCanvas ? hex(0xECECED) : hex(0x9A9B9E))
    drawText("Canvas", stageX + 134, tabY + 10, size: 12.5, weight: .medium, color: spec.showCanvas ? hex(0xECECED) : hex(0x9A9B9E))
    drawText("+", stageX + 194, tabY + 9, size: 15, color: hex(0x9A9B9E))

    // Flush Date divider (1px line meets the 28px pill flush!)
    let divY = tabY + 50
    fillRounded(ctx, stageX, divY + 13, stageW, 1, 0, hex(0x2B2D31))
    fillRounded(ctx, stageX + stageW / 2.0 - 40, divY, 80, 26, 13, hex(0x1A1D21))
    strokeRounded(ctx, stageX + stageW / 2.0 - 40, divY, 80, 26, 13, 1, hex(0x383A3F))
    drawText("Today", stageX + stageW / 2.0, divY + 5.5, size: 12, weight: .semibold, color: hex(0xD1D2D3), align: .center)

    // Messages
    var my = divY + 34
    for msg in spec.messages {
        let msgH = msg.text.count > 86 ? 68.0 : 48.0
        let extraReactH = msg.reactions.isEmpty ? 0.0 : 28.0
        let totalH = msgH + extraReactH

        if msg.highlight > 0.01 {
            fillRounded(ctx, stageX + 8, my - 6, stageW - 16, totalH + 6, 8, hex(0x2BAC76, CGFloat(0.16 * msg.highlight)))
            strokeRounded(ctx, stageX + 8, my - 6, stageW - 16, totalH + 6, 8, 1.2, hex(0x2BAC76, CGFloat(0.55 * msg.highlight)))
        }

        // 36x36 Avatar
        fillRounded(ctx, stageX + 20, my, 36, 36, 7, hex(msg.color))
        drawText(msg.initials, stageX + 38, my + 10, size: 13, weight: .bold, color: .white, align: .center)

        // Author + timestamp
        drawText(msg.author, stageX + 68, my - 1, size: 14, weight: .bold, color: hex(0xECECED))
        drawText(msg.time, stageX + 68 + Double(msg.author.count) * 8.1 + 14, my + 1, size: 11.5, color: hex(0x7C7E82))

        // Message body
        drawText(msg.text, stageX + 68, my + 20, size: 13.5, weight: .regular, color: hex(0xD1D2D3), maxWidth: stageW - 92)

        // Reactions
        if !msg.reactions.isEmpty {
            var rxPos = stageX + 68
            let ryPos = my + msgH - 4
            for (emoji, cnt, active) in msg.reactions {
                let pillW = 48.0
                fillRounded(ctx, rxPos, ryPos, pillW, 22, 11, active ? hex(0x1D9BD1, 0.22) : hex(0x222529))
                strokeRounded(ctx, rxPos, ryPos, pillW, 22, 11, 1, active ? hex(0x1D9BD1) : hex(0x383A3F))
                drawText("\(emoji) \(cnt)", rxPos + pillW / 2.0, ryPos + 3.5, size: 11.5, color: hex(0xE5E7EB), align: .center)
                rxPos += pillW + 6
            }
        }

        my += totalH + 12
    }

    // Typing indicator above composer
    let compH = 112.0
    let compY = innerY + innerH - compH - 16
    if !spec.typingLabel.isEmpty {
        let dotPulse = 0.5 + 0.5 * sin(t * 7.0)
        fillRounded(ctx, stageX + 20, compY - 17, 6, 6, 3, hex(0x2BAC76, CGFloat(0.45 + 0.55 * dotPulse)))
        drawText(spec.typingLabel, stageX + 32, compY - 22, size: 12, weight: .medium, color: hex(0x9CA3AF))
    }

    // Slack IA4 Composer Card (exact focus border + grouped toolbar + monochrome footer + Split Send Button)
    let compX = stageX + 20
    let compW = stageW - 40
    fillRounded(ctx, compX, compY, compW, compH, 8, hex(0x222529))
    strokeRounded(ctx, compX, compY, compW, compH, 8, 1.0, spec.composerFocused ? hex(0x818385) : hex(0x565856))

    // Grouped formatting toolbar (subtle vertical hairlines, no heavy horizontal bar)
    drawText("B   I   S", compX + 14, compY + 8, size: 12.5, weight: .semibold, color: hex(0xABABAD))
    fillRounded(ctx, compX + 78, compY + 9, 1, 15, 0, hex(0x383A3F))
    drawText("🔗   •   </>", compX + 90, compY + 8, size: 12, weight: .medium, color: hex(0xABABAD))

    // Composer text or placeholder + blinking caret
    if spec.composerText.isEmpty {
        drawText("Message \(spec.dmPeerName)", compX + 14, compY + 41, size: 14, color: hex(0x9A9B9E))
        if spec.composerFocused && Int(t * 2.2) % 2 == 0 {
            fillRounded(ctx, compX + 13, compY + 41, 1.5, 18, 1, hex(0x1D9BD1))
        }
    } else {
        drawText(spec.composerText, compX + 14, compY + 40, size: 14, color: hex(0xECECED), maxWidth: compW - 28)
    }

    // Bottom monochrome toolbar + Slack Split Send Button ([paper-plane | ▾])
    fillRounded(ctx, compX + 12, compY + compH - 32, 24, 24, 12, hex(0xFFFFFF, 0.08))
    drawText("+", compX + 24, compY + compH - 29.5, size: 15, color: hex(0xABABAD), align: .center)
    drawText("Aa   ☺   @   |   /", compX + 46, compY + compH - 27, size: 12.5, color: hex(0x9A9B9E))

    let sendActive = !spec.composerText.isEmpty || spec.sendFlash > 0.05
    let sendW = 56.0
    let sendX = compX + compW - sendW - 10
    let sendY = compY + compH - 32
    if sendActive {
        fillRounded(ctx, sendX, sendY, sendW, 26, 4, spec.sendFlash > 0.05 ? hex(0x22C55E) : hex(0x007A5A))
    }
    drawMonoIcon(ctx, "send", sendX + 16, sendY + 13, 13, sendActive ? .white : hex(0x616266))
    fillRounded(ctx, sendX + 34, sendY + 5, 1, 16, 0, sendActive ? hex(0xFFFFFF, 0.25) : hex(0xFFFFFF, 0.08))
    drawText("▾", sendX + 45, sendY + 6.5, size: 10, color: sendActive ? .white : hex(0x616266), align: .center)

    // --- 3C. OPTIONAL LIVE CANVAS RIGHT PANE ---
    if spec.showCanvas {
        let cx0 = stageX + stageW
        fillRounded(ctx, cx0, innerY, canvasW, innerH, 0, hex(0x1A1D21))
        fillRounded(ctx, cx0, innerY, 1, innerH, 0, hex(0x2B2D31))
        fillRounded(ctx, cx0, innerY + 48, canvasW, 1, 0, hex(0x2B2D31))
        drawText("Canvas", cx0 + 16, innerY + 14, size: 15, weight: .bold, color: .white)
        fillRounded(ctx, cx0 + canvasW - 82, innerY + 13, 66, 22, 5, hex(0x1D9BD1, 0.22))
        drawText("Live Sync", cx0 + canvasW - 49, innerY + 17, size: 10.5, weight: .semibold, color: hex(0x38BDF8), align: .center)

        drawText("Alice & Bob — Notes", cx0 + 16, innerY + 64, size: 15, weight: .bold, color: .white)
        drawText("Launch Checklist", cx0 + 16, innerY + 96, size: 12.5, weight: .bold, color: hex(0xD1D2D3))

        let items = [
            ("Pure native Rust (0 WebViews)", true),
            ("Match Slack Aubergine UI", true),
            ("Stream Chat WSS live DM", true),
            ("Stream Video Rust Huddles", true),
        ]
        var cy0 = innerY + 122
        for (txt, done) in items {
            fillRounded(ctx, cx0 + 16, cy0, canvasW - 32, 34, 6, hex(0x222529))
            fillRounded(ctx, cx0 + 24, cy0 + 9, 16, 16, 4, done ? hex(0x2BAC76) : hex(0x1A1D21))
            if done {
                drawText("✓", cx0 + 32, cy0 + 9, size: 11.5, weight: .bold, color: .white, align: .center)
            }
            drawText(txt, cx0 + 48, cy0 + 9, size: 12, color: done ? hex(0x9CA3AF) : hex(0xE5E7EB))
            cy0 += 42
        }
    }

    ctx.restoreGState() // inner clip
    strokeRounded(ctx, x, y, w, h, 14, 1.2, hex(0xFFFFFF, 0.16))
    ctx.restoreGState() // window transform/clip
}

// MARK: - macOS Pointer Cursor
func drawMacCursor(_ ctx: CGContext, _ x: Double, _ y: Double, _ pressed: Bool) {
    ctx.saveGState()
    let sc = pressed ? 0.90 : 1.0
    let p = CGMutablePath()
    p.move(to: flipPoint(x, y))
    p.addLine(to: flipPoint(x, y + 24 * sc))
    p.addLine(to: flipPoint(x + 6.5 * sc, y + 18.5 * sc))
    p.addLine(to: flipPoint(x + 11.2 * sc, y + 27 * sc))
    p.addLine(to: flipPoint(x + 14.5 * sc, y + 25.2 * sc))
    p.addLine(to: flipPoint(x + 10.0 * sc, y + 16.8 * sc))
    p.addLine(to: flipPoint(x + 17.5 * sc, y + 16.5 * sc))
    p.closeSubpath()

    ctx.setShadow(offset: CGSize(width: 0, height: -2), blur: 5, color: NSColor(white: 0, alpha: 0.55).cgColor)
    ctx.setFillColor(NSColor.black.cgColor)
    ctx.addPath(p)
    ctx.fillPath()
    ctx.setStrokeColor(NSColor.white.cgColor)
    ctx.setLineWidth(1.8)
    ctx.addPath(p)
    ctx.strokePath()
    ctx.restoreGState()
}

// MARK: - Subtle Floating Callout Pill
func drawCalloutPill(_ ctx: CGContext, _ text: String, _ cx: Double, _ y: Double, _ alpha: Double, accent: UInt32 = 0x2BAC76) {
    guard alpha > 0.01 else { return }
    let w = Double(text.count) * 8.4 + 44
    let h = 36.0
    let x = cx - w / 2.0
    ctx.saveGState()
    ctx.setAlpha(CGFloat(alpha))
    drawShadowBox(ctx, x, y, w, h, 18, hex(0x16141F, 0.94), blur: 18, alpha: 0.5)
    strokeRounded(ctx, x, y, w, h, 18, 1.3, hex(accent, 0.85))
    fillRounded(ctx, x + 15, y + 14, 8, 8, 4, hex(accent))
    drawText(text, x + 30, y + 9, size: 14, weight: .semibold, color: .white)
    ctx.restoreGState()
}

// MARK: - End Screen: Before (Slack.app Electron) vs After (fast_slack Native Rust)
func drawMetricsEndScreen(_ ctx: CGContext, _ localT: Double) {
    let fade = easeOutCubic(progress(localT, 0.0, 0.6))
    ctx.saveGState()
    ctx.setAlpha(CGFloat(fade))

    // Clean dark studio keynote backdrop
    drawDesktopBackground(ctx)
    fillRounded(ctx, 0, 0, Double(W), Double(H), 0, hex(0x09080F, 0.68))

    // Top Header: Icon + Title + Subtitle
    let headerP = easeOutCubic(progress(localT, 0.1, 0.7))
    let headerY = lerp(88, 66, headerP)
    drawFastSlackIcon(ctx, 184, headerY + 34, 68)
    drawText("fast_slack", 238, headerY + 4, size: 44, weight: .bold, color: .white)
    drawText("Slack rebuilt in 100% Pure Native Rust · GPUI Metal + Stream Chat WSS + Stream Video SFU", 240, headerY + 56, size: 18, weight: .medium, color: hex(0xA1A1AA))

    // Hardware pill top-right
    fillRounded(ctx, Double(W) - 410, headerY + 14, 310, 38, 19, hex(0xFFFFFF, 0.08))
    strokeRounded(ctx, Double(W) - 410, headerY + 14, 310, 38, 19, 1, hex(0xFFFFFF, 0.15))
    drawText("Apple M4 Pro · macOS · Live Measured", Double(W) - 255, headerY + 24, size: 14, weight: .semibold, color: hex(0xE4E4E7), align: .center)

    // Legend row
    let legY = 178.0
    fillRounded(ctx, 150, legY + 5, 16, 16, 4, hex(0xE01E5A))
    drawText("Before: Slack.app (Electron / Chromium)", 176, legY + 2, size: 16, weight: .semibold, color: hex(0xD4D4D8))

    fillRounded(ctx, 560, legY + 5, 16, 16, 4, hex(0x2BAC76))
    drawText("After: fast_slack (Pure Native Rust · 0 WebViews)", 586, legY + 2, size: 16, weight: .semibold, color: .white)

    // 6 Animated Before / After Metric Cards (2 columns x 3 rows)
    struct MetricCard {
        let title: String
        let beforeLabel: String
        let afterLabel: String
        let badge: String
        let ratio: Double // after / before bar ratio (0..1)
        let delay: Double
    }

    let cards: [MetricCard] = [
        MetricCard(title: "Total RSS Memory (All Processes)", beforeLabel: "1,172.4 MB", afterLabel: "70.5 MB", badge: "16.6× LOWER", ratio: 70.5 / 1172.4, delay: 0.35),
        MetricCard(title: "Physical Memory Footprint", beforeLabel: "579.2 MB", afterLabel: "58.0 MB", badge: "10.0× LOWER", ratio: 58.0 / 579.2, delay: 0.50),
        MetricCard(title: "OS Processes & Threads", beforeLabel: "7 procs · 131 threads", afterLabel: "1 proc · 9 threads", badge: "14.6× FEWER", ratio: 9.0 / 131.0, delay: 0.65),
        MetricCard(title: "On-Disk App Footprint", beforeLabel: "273.0 MB", afterLabel: "20.8 MB", badge: "13.1× SMALLER", ratio: 20.8 / 273.0, delay: 0.80),
        MetricCard(title: "Steady-State Idle CPU", beforeLabel: "2.2% CPU", afterLabel: "0.0% CPU", badge: "ON-DEMAND METAL", ratio: 0.02, delay: 0.95),
        MetricCard(title: "WebView / Browser Engine Links", beforeLabel: "Chromium + Electron", afterLabel: "0 WebViews", badge: "100% NATIVE RUST", ratio: 0.02, delay: 1.10),
    ]

    let cardW = 790.0
    let cardH = 216.0
    let gapX = 40.0
    let gapY = 26.0
    let startX = 150.0
    let startY = 228.0

    for (i, c) in cards.enumerated() {
        let col = i % 2
        let row = i / 2
        let cx = startX + Double(col) * (cardW + gapX)
        let cy = startY + Double(row) * (cardH + gapY)

        let cardAnim = easeOutCubic(progress(localT, c.delay, c.delay + 0.55))
        let barAnim = easeOutCubic(progress(localT, c.delay + 0.25, c.delay + 1.15))
        let yOff = lerp(24, 0, cardAnim)

        ctx.saveGState()
        ctx.setAlpha(CGFloat(fade * cardAnim))

        drawShadowBox(ctx, cx, cy + yOff, cardW, cardH, 18, hex(0x161421, 0.95), blur: 24, alpha: 0.45)
        strokeRounded(ctx, cx, cy + yOff, cardW, cardH, 18, 1.2, hex(0xFFFFFF, 0.10))

        // Card title + green improvement pill
        drawText(c.title, cx + 26, cy + yOff + 22, size: 17, weight: .semibold, color: hex(0xE4E4E7))

        let bw = Double(c.badge.count) * 8.2 + 28
        fillRounded(ctx, cx + cardW - bw - 24, cy + yOff + 18, bw, 28, 14, hex(0x2BAC76, 0.22))
        strokeRounded(ctx, cx + cardW - bw - 24, cy + yOff + 18, bw, 28, 14, 1, hex(0x2BAC76, 0.85))
        drawText(c.badge, cx + cardW - bw / 2.0 - 24, cy + yOff + 24, size: 12.5, weight: .bold, color: hex(0x4ADE80), align: .center)

        // Before bar
        let maxBarW = cardW - 52
        let bar1Y = cy + yOff + 68
        drawText("Before  ·  Slack.app", cx + 26, bar1Y, size: 13.5, weight: .medium, color: hex(0xA1A1AA))
        drawText(c.beforeLabel, cx + cardW - 26, bar1Y - 2, size: 15, weight: .bold, color: hex(0xFDA4AF), align: .right)

        fillRounded(ctx, cx + 26, bar1Y + 24, maxBarW, 16, 8, hex(0xFFFFFF, 0.07))
        fillRounded(ctx, cx + 26, bar1Y + 24, max(16.0, maxBarW * barAnim), 16, 8, hex(0xE01E5A, 0.85))

        // After bar
        let bar2Y = cy + yOff + 132
        drawText("After  ·  fast_slack (Rust)", cx + 26, bar2Y, size: 13.5, weight: .medium, color: hex(0xE4E4E7))
        drawText(c.afterLabel, cx + cardW - 26, bar2Y - 4, size: 19, weight: .bold, color: hex(0x4ADE80), align: .right)

        fillRounded(ctx, cx + 26, bar2Y + 26, maxBarW, 18, 9, hex(0xFFFFFF, 0.07))
        let afterW = max(18.0, maxBarW * max(0.03, c.ratio) * barAnim)
        fillRounded(ctx, cx + 26, bar2Y + 26, afterW, 18, 9, hex(0x2BAC76))

        ctx.restoreGState()
    }

    // Bottom footer bar
    let footAnim = easeOutCubic(progress(localT, 1.8, 2.5))
    ctx.saveGState()
    ctx.setAlpha(CGFloat(fade * footAnim))
    let fy = Double(H) - 96.0
    fillRounded(ctx, 150, fy, Double(W) - 300, 56, 14, hex(0xFFFFFF, 0.05))
    strokeRounded(ctx, 150, fy, Double(W) - 300, 56, 14, 1, hex(0xFFFFFF, 0.12))
    drawText("Built with GPUI (Metal)  ·  Stream Chat REST/WSS  ·  GetStream/stream-video-rust (SFU Huddles)", 178, fy + 17, size: 16, weight: .semibold, color: hex(0xE4E4E7))
    drawText("Active Scroll: 9.91 ms avg · 0.11 ms jitter", Double(W) - 178, fy + 18, size: 15, weight: .bold, color: hex(0x38BDF8), mono: true, align: .right)
    ctx.restoreGState()

    ctx.restoreGState()
}

// MARK: - Master Timeline Frame Renderer
func renderFrame(_ ctx: CGContext, _ frameIdx: Int) {
    let t = Double(frameIdx) / FPS

    // Scene 4: Metrics End Screen (14.5s -> 22.0s)
    if t >= 15.1 {
        drawMetricsEndScreen(ctx, t - 14.5)
        return
    }

    // Desktop + Menu Bar
    drawDesktopBackground(ctx)
    drawMacMenuBar(ctx, activeApp: t >= 2.8 ? "fast_slack" : "Finder")

    // --- Timeline Variables ---
    // 0.0 - 2.4s: Cursor glides to fast_slack Dock icon & hovers
    // 2.4 - 2.8s: Clicks icon (scale down + ripple + bounce)
    // 2.8 - 3.3s: Window zooms open from Dock ("startup")
    // 3.3 - 5.8s: Single Alice window live with Canvas & channels + startup badge
    // 5.8 - 7.0s: Transitions into side-by-side Dual Client view (Alice left + Bob right)
    // 7.0 - 10.1s: Alice types message live -> Bob shows "Alice Chen is typing..."
    // 10.1 - 10.6s: Alice clicks Send -> Stream WSS pulse -> Bob receives live!
    // 11.4 - 13.8s: Bob reacts 🚀 & sends reply -> Alice receives live!
    // 14.5 - 15.1s: Smooth crossfade to End Screen

    let dockHeroX = (Double(W) - 540.0) / 2.0 + 322.0
    let dockHeroY = Double(H) - 60.0

    // Dock icon magnification & click animation
    let hoverIn = easeOutCubic(progress(t, 1.2, 1.9))
    let clickDown = progress(t, 2.35, 2.50)
    let clickUp = progress(t, 2.50, 2.68)
    let clickPressAmt = clickDown - clickUp
    let iconScale = 1.0 + 0.24 * hoverIn * (1.0 - easeOutCubic(progress(t, 3.0, 3.6))) - 0.14 * clickPressAmt
    let bounceP = progress(t, 2.55, 3.15)
    let iconBounceY = sin(bounceP * Double.pi) * 24.0
    let clickRipple = progress(t, 2.48, 3.15)
    let hoverTooltip = hoverIn * (1.0 - easeOutCubic(progress(t, 2.55, 2.85)))

    // Draw Dock (fades down slightly during split two-client view so windows have max breathing room)
    let dockHide = easeInOutCubic(progress(t, 5.8, 6.6))
    ctx.saveGState()
    ctx.translateBy(x: 0, y: CGFloat(-dockHide * 120.0))
    drawMacDock(ctx, iconScale: iconScale, iconBounceY: iconBounceY, runningDot: t >= 2.75, hoverTooltip: hoverTooltip, clickRipple: clickRipple)
    ctx.restoreGState()

    // Base starter messages in DM (Alice <-> Bob)
    let baseMsgs: [DemoMessage] = [
        DemoMessage(
            author: "Bob Martinez", initials: "BM", color: 0x1264A3, time: "5:18 PM",
            text: "Hey Alice! Ready to test real-time two-client DMs over Stream Chat?",
            reactions: [], highlight: 0
        ),
        DemoMessage(
            author: "Alice Chen", initials: "AC", color: 0x4A154B, time: "5:19 PM",
            text: "Live and connected on native Rust GPUI Metal — zero Electron, zero WebViews!",
            reactions: [("👍", 1, true)], highlight: 0
        ),
    ]

    let aliceFullMsg = "Hey Bob! Live over Stream Chat WSS — 58 MB RAM, 100% native Rust! 🦀⚡"
    let bobFullMsg = "Received instantly! Smooth 100+ FPS & 16.6× less RAM than Slack.app! 🔥"

    let aliceSent = t >= 10.15
    let bobReceived = t >= 10.42
    let bobReacted = t >= 11.45
    let bobSent = t >= 12.65
    let aliceReceivedBob = t >= 12.90

    let aliceHighlightNew = bobReceived ? (1.0 - easeOutCubic(progress(t, 10.42, 11.8))) : 0.0
    let bobReplyHighlight = aliceReceivedBob ? (1.0 - easeOutCubic(progress(t, 12.90, 14.3))) : 0.0

    // Typing progress for Alice (7.2s -> 9.8s)
    let aliceTypeP = progress(t, 7.2, 9.8)
    let aliceTypedCount = aliceSent ? 0 : Int(Double(aliceFullMsg.count) * aliceTypeP)
    let aliceComposerText = aliceSent ? "" : String(aliceFullMsg.prefix(aliceTypedCount))
    let aliceIsTyping = t >= 7.25 && !aliceSent

    // Typing progress for Bob (11.6s -> 12.55s)
    let bobTypeP = progress(t, 11.6, 12.55)
    let bobTypedCount = bobSent ? 0 : Int(Double(bobFullMsg.count) * bobTypeP)
    let bobComposerText = bobSent ? "" : String(bobFullMsg.prefix(bobTypedCount))
    let bobIsTyping = t >= 11.65 && !bobSent

    // Assemble message lists for Alice & Bob
    var aliceMsgs = baseMsgs
    var bobMsgs = baseMsgs

    if aliceSent {
        let reacts: [(String, Int, Bool)] = bobReacted ? [("🚀", 1, false)] : []
        aliceMsgs.append(DemoMessage(
            author: "Alice Chen", initials: "AC", color: 0x4A154B, time: "5:20 PM",
            text: aliceFullMsg, reactions: reacts, highlight: 0
        ))
    }
    if bobReceived {
        let reacts: [(String, Int, Bool)] = bobReacted ? [("🚀", 1, true)] : []
        bobMsgs.append(DemoMessage(
            author: "Alice Chen", initials: "AC", color: 0x4A154B, time: "5:20 PM",
            text: aliceFullMsg, reactions: reacts, highlight: aliceHighlightNew
        ))
    }
    if bobSent {
        bobMsgs.append(DemoMessage(
            author: "Bob Martinez", initials: "BM", color: 0x1264A3, time: "5:20 PM",
            text: bobFullMsg, reactions: [("🔥", 1, true)], highlight: 0
        ))
    }
    if aliceReceivedBob {
        aliceMsgs.append(DemoMessage(
            author: "Bob Martinez", initials: "BM", color: 0x1264A3, time: "5:20 PM",
            text: bobFullMsg, reactions: [("🔥", 1, false)], highlight: bobReplyHighlight
        ))
    }

    // Window layout interpolation: Startup zoom -> Single centered -> Split Dual Client
    if t >= 2.75 {
        let launchP = easeOutBack(progress(t, 2.75, 3.22))
        let launchAlpha = easeOutCubic(progress(t, 2.75, 3.05))
        let splitP = easeInOutCubic(progress(t, 5.8, 6.85))

        // Single centered window rect
        let singleX = 250.0, singleY = 74.0, singleW = 1420.0, singleH = 870.0
        // Left client (Alice) in split mode
        let leftX = 34.0, leftY = 82.0, splitW = 910.0, splitH = 928.0
        // Right client (Bob) in split mode
        let rightX = 976.0, rightY = 82.0

        let ax = lerp(lerp(dockHeroX - singleW / 2, singleX, clamp(launchP)), leftX, splitP)
        let ay = lerp(lerp(dockHeroY - singleH / 2, singleY, clamp(launchP)), leftY, splitP)
        let aw = lerp(singleW, splitW, splitP)
        let ah = lerp(singleH, splitH, splitP)

        let aliceSpec = WindowSpec(
            x: ax, y: ay, w: aw, h: ah,
            profileHandle: "alice", profileInitials: "AC", profileColor: 0x4A154B,
            dmPeerName: "Bob Martinez", dmPeerInitials: "BM", dmPeerColor: 0x1264A3,
            messages: aliceMsgs,
            typingLabel: bobIsTyping ? "Bob Martinez is typing…" : "",
            composerText: aliceComposerText,
            composerFocused: t >= 7.0 && t < 10.5,
            sendFlash: t >= 10.12 ? (1.0 - easeOutCubic(progress(t, 10.12, 10.55))) : 0.0,
            showCanvas: splitP < 0.25,
            compact: splitP > 0.45,
            scale: lerp(0.18, 1.0, launchP),
            alpha: launchAlpha
        )
        drawSlackWindow(ctx, aliceSpec, t)

        // Bob's window slides in smoothly from right during split transition
        if splitP > 0.02 {
            let bobSlide = easeOutCubic(progress(t, 6.05, 6.95))
            let bx = lerp(Double(W) + 80.0, rightX, bobSlide)
            let bobSpec = WindowSpec(
                x: bx, y: rightY, w: splitW, h: splitH,
                profileHandle: "bob", profileInitials: "BM", profileColor: 0x1264A3,
                dmPeerName: "Alice Chen", dmPeerInitials: "AC", dmPeerColor: 0x4A154B,
                messages: bobMsgs,
                typingLabel: aliceIsTyping ? "Alice Chen is typing…" : "",
                composerText: bobComposerText,
                composerFocused: t >= 11.55 && t < 12.9,
                sendFlash: t >= 12.62 ? (1.0 - easeOutCubic(progress(t, 12.62, 13.0))) : 0.0,
                showCanvas: false,
                compact: true,
                scale: 1.0,
                alpha: bobSlide
            )
            drawSlackWindow(ctx, bobSpec, t)
        }

        // Top Window Role Labels during dual-client scene
        if splitP > 0.5 {
            let lblAlpha = easeOutCubic(progress(t, 6.5, 7.1))
            drawCalloutPill(ctx, "Client A · Alice Chen (--profile alice)", leftX + splitW / 2.0, 38, lblAlpha, accent: 0xA855F7)
            drawCalloutPill(ctx, "Client B · Bob Martinez (--profile bob)", rightX + splitW / 2.0, 38, lblAlpha, accent: 0x38BDF8)
        }

        // Live WSS packet delivery pill flashing between windows!
        if t >= 10.15 && t <= 11.45 {
            let pulseIn = easeOutCubic(progress(t, 10.15, 10.35))
            let pulseOut = 1.0 - easeOutCubic(progress(t, 11.05, 11.45))
            drawCalloutPill(ctx, "⚡ Stream Chat WSS · Delivered in \(LIVE_WSS_MS)ms", Double(W) / 2.0, Double(H) - 56, pulseIn * pulseOut, accent: 0x2BAC76)
        }
        if t >= 12.65 && t <= 14.2 {
            let pulseIn = easeOutCubic(progress(t, 12.65, 12.85))
            let pulseOut = 1.0 - easeOutCubic(progress(t, 13.7, 14.2))
            drawCalloutPill(ctx, "⚡ Live Two-Way Sync · Zero WebViews · 58 MB RAM", Double(W) / 2.0, Double(H) - 56, pulseIn * pulseOut, accent: 0x2BAC76)
        }
    }

    // Scene 2 Startup Callout Pill (3.25s -> 5.75s)
    if t >= 3.25 && t <= 5.8 {
        let pIn = easeOutCubic(progress(t, 3.25, 3.65))
        let pOut = 1.0 - easeOutCubic(progress(t, 5.3, 5.8))
        drawCalloutPill(ctx, "Instant Native Rust Startup · GPUI Metal · 58 MB RAM · 0 WebViews", Double(W) / 2.0, 36, pIn * pOut, accent: 0x2BAC76)
    }

    // Animated Cursor Path across Scene 1 -> Scene 3
    var cursorX = 640.0
    var cursorY = 480.0
    var cursorPressed = false
    var cursorVisible = true

    if t < 2.35 {
        let p = easeInOutCubic(progress(t, 0.35, 1.85))
        cursorX = lerp(640.0, dockHeroX + 4, p)
        cursorY = lerp(460.0, dockHeroY + 2, p)
    } else if t < 2.75 {
        cursorX = dockHeroX + 4
        cursorY = dockHeroY + 2
        cursorPressed = t >= 2.38 && t <= 2.56
    } else if t < 6.8 {
        let p = easeInOutCubic(progress(t, 3.3, 4.2))
        cursorX = lerp(dockHeroX + 4, 960.0, p)
        cursorY = lerp(dockHeroY + 2, 540.0, p)
    } else if t < 7.2 {
        let p = easeInOutCubic(progress(t, 6.8, 7.15))
        cursorX = lerp(960.0, 560.0, p)
        cursorY = lerp(540.0, 962.0, p)
    } else if t < 9.85 {
        cursorX = 560.0
        cursorY = 962.0
    } else if t < 10.25 {
        // Move to Alice's Send button and click!
        let p = easeInOutCubic(progress(t, 9.85, 10.10))
        cursorX = lerp(560.0, 872.0, p)
        cursorY = lerp(962.0, 968.0, p)
        cursorPressed = t >= 10.10 && t <= 10.22
    } else if t < 11.55 {
        // Glide to Bob's window to react 🚀
        let p = easeInOutCubic(progress(t, 10.65, 11.35))
        cursorX = lerp(872.0, 1460.0, p)
        cursorY = lerp(968.0, 460.0, p)
        cursorPressed = t >= 11.40 && t <= 11.52
    } else if t < 12.75 {
        // Move to Bob's Send button
        let p = easeInOutCubic(progress(t, 12.25, 12.60))
        cursorX = lerp(1460.0, 1814.0, p)
        cursorY = lerp(460.0, 968.0, p)
        cursorPressed = t >= 12.60 && t <= 12.72
    } else {
        cursorVisible = false
    }

    if cursorVisible && t < 14.5 {
        drawMacCursor(ctx, cursorX, cursorY, cursorPressed)
    }

    // Cross-fade into End Screen (14.5s -> 15.1s)
    if t >= 14.5 {
        let cf = easeInOutCubic(progress(t, 14.5, 15.1))
        ctx.saveGState()
        ctx.setAlpha(CGFloat(cf))
        drawMetricsEndScreen(ctx, t - 14.5)
        ctx.restoreGState()
    }
}

// MARK: - Main Render Loop -> Stdout Raw BGRA Stream
let colorSpace = CGColorSpaceCreateDeviceRGB()
let bytesPerRow = W * 4
let bitmapInfo = CGBitmapInfo.byteOrder32Little.rawValue | CGImageAlphaInfo.premultipliedFirst.rawValue
var buffer = [UInt8](repeating: 0, count: bytesPerRow * H)
let stdoutHandle = FileHandle.standardOutput

buffer.withUnsafeMutableBytes { rawPtr in
    guard let base = rawPtr.baseAddress,
          let ctx = CGContext(
              data: base,
              width: W,
              height: H,
              bitsPerComponent: 8,
              bytesPerRow: bytesPerRow,
              space: colorSpace,
              bitmapInfo: bitmapInfo
          ) else {
        fputs("Failed to create CGContext\n", stderr)
        exit(1)
    }

    let nsCtx = NSGraphicsContext(cgContext: ctx, flipped: false)
    NSGraphicsContext.current = nsCtx

    for frame in 0..<TOTAL_FRAMES {
        autoreleasepool {
            renderFrame(ctx, frame)
            let data = Data(bytesNoCopy: base, count: bytesPerRow * H, deallocator: .none)
            stdoutHandle.write(data)
        }
        if frame % 120 == 0 {
            let pct = Int(Double(frame) / Double(TOTAL_FRAMES) * 100.0)
            fputs("[render] frame \(frame)/\(TOTAL_FRAMES) (\(pct)%)\n", stderr)
        }
    }
    fputs("[render] done (\(TOTAL_FRAMES) frames @ \(Int(FPS))fps)\n", stderr)
}

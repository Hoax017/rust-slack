import AVFoundation
import CoreGraphics
import CoreImage
import CoreText
import Foundation
import ImageIO
import UniformTypeIdentifiers

// MARK: - Constants & Easing

let W = 1920
let H = 1080
let FPS = 60.0
let TOTAL_DURATION = 29.5
let TOTAL_FRAMES = Int(round(TOTAL_DURATION * FPS)) // 1770 frames

@inline(__always)
func clamp01(_ x: Double) -> Double { max(0.0, min(1.0, x)) }

@inline(__always)
func easeOutCubic(_ x: Double) -> Double {
    let t = clamp01(x)
    return 1.0 - pow(1.0 - t, 3.0)
}

@inline(__always)
func easeOutQuint(_ x: Double) -> Double {
    let t = clamp01(x)
    return 1.0 - pow(1.0 - t, 5.0)
}

@inline(__always)
func easeInOutCubic(_ x: Double) -> Double {
    let t = clamp01(x)
    return t < 0.5 ? 4 * t * t * t : 1 - pow(-2 * t + 2, 3) / 2
}

@inline(__always)
func lerp(_ a: Double, _ b: Double, _ t: Double) -> Double { a + (b - a) * t }

@inline(__always)
func rgba(_ hex: UInt32, _ alpha: CGFloat = 1.0) -> CGColor {
    let r = CGFloat((hex >> 16) & 0xFF) / 255.0
    let g = CGFloat((hex >> 8) & 0xFF) / 255.0
    let b = CGFloat(hex & 0xFF) / 255.0
    return CGColor(colorSpace: CGColorSpaceCreateDeviceRGB(), components: [r, g, b, alpha])!
}

// MARK: - Sequential Video Frame Reader

final class VideoClipReader {
    private let asset: AVAsset
    private var reader: AVAssetReader?
    private var output: AVAssetReaderTrackOutput?
    private var lastImage: CGImage?
    private var currentFrameIndex = -1
    private let ciContext = CIContext(options: [.useSoftwareRenderer: false])

    init(path: String) {
        self.asset = AVURLAsset(url: URL(fileURLWithPath: path))
        reset()
    }

    func reset() {
        reader?.cancelReading()
        guard let track = asset.tracks(withMediaType: .video).first else {
            fatalError("No video track in asset")
        }
        let r = try! AVAssetReader(asset: asset)
        let settings: [String: Any] = [
            kCVPixelBufferPixelFormatTypeKey as String: Int(kCVPixelFormatType_32BGRA)
        ]
        let out = AVAssetReaderTrackOutput(track: track, outputSettings: settings)
        out.alwaysCopiesSampleData = false
        r.add(out)
        r.startReading()
        self.reader = r
        self.output = out
        self.currentFrameIndex = -1
    }

    func frame(at targetIndex: Int) -> CGImage? {
        if targetIndex < currentFrameIndex {
            reset()
        }
        while currentFrameIndex < targetIndex {
            guard let sb = output?.copyNextSampleBuffer() else {
                return lastImage
            }
            currentFrameIndex += 1
            if currentFrameIndex == targetIndex {
                if let pb = CMSampleBufferGetImageBuffer(sb) {
                    let ci = CIImage(cvPixelBuffer: pb)
                    if let cg = ciContext.createCGImage(ci, from: ci.extent) {
                        lastImage = cg
                    }
                }
            }
        }
        return lastImage
    }
}

func loadImage(_ path: String) -> CGImage {
    let url = URL(fileURLWithPath: path) as CFURL
    guard let src = CGImageSourceCreateWithURL(url, nil),
          let img = CGImageSourceCreateImageAtIndex(src, 0, nil) else {
        fatalError("Failed to load image: \(path)")
    }
    return img
}

func savePNG(_ image: CGImage, to path: String) {
    let url = URL(fileURLWithPath: path) as CFURL
    guard let dest = CGImageDestinationCreateWithURL(url, UTType.png.identifier as CFString, 1, nil) else {
        fatalError("Failed to create PNG destination: \(path)")
    }
    CGImageDestinationAddImage(dest, image, nil)
    CGImageDestinationFinalize(dest)
}

// MARK: - CoreGraphics Drawing Primitives (Top-Left Coordinate System)

func roundedRectPath(_ rect: CGRect, radius: CGFloat) -> CGPath {
    CGPath(roundedRect: rect, cornerWidth: radius, cornerHeight: radius, transform: nil)
}

func fillRounded(_ ctx: CGContext, _ rect: CGRect, radius: CGFloat, color: CGColor) {
    ctx.saveGState()
    ctx.setFillColor(color)
    ctx.addPath(roundedRectPath(rect, radius: radius))
    ctx.fillPath()
    ctx.restoreGState()
}

func strokeRounded(_ ctx: CGContext, _ rect: CGRect, radius: CGFloat, color: CGColor, width: CGFloat = 1.0) {
    ctx.saveGState()
    ctx.setStrokeColor(color)
    ctx.setLineWidth(width)
    ctx.addPath(roundedRectPath(rect, radius: radius))
    ctx.strokePath()
    ctx.restoreGState()
}

func drawImageTopLeft(_ ctx: CGContext, _ img: CGImage, in rect: CGRect, alpha: CGFloat = 1.0) {
    ctx.saveGState()
    ctx.setAlpha(alpha)
    ctx.interpolationQuality = .high
    // Flip vertically inside rect because our CGContext is flipped to top-left origin
    ctx.translateBy(x: rect.minX, y: rect.maxY)
    ctx.scaleBy(x: 1.0, y: -1.0)
    ctx.draw(img, in: CGRect(x: 0, y: 0, width: rect.width, height: rect.height))
    ctx.restoreGState()
}

func drawImageCover(_ ctx: CGContext, _ img: CGImage, in rect: CGRect, zoom: CGFloat = 1.0, panX: CGFloat = 0.0, panY: CGFloat = 0.0, alpha: CGFloat = 1.0) {
    let iw = CGFloat(img.width)
    let ih = CGFloat(img.height)
    let scale = max(rect.width / iw, rect.height / ih) * zoom
    let dw = iw * scale
    let dh = ih * scale
    let dx = rect.midX - dw * 0.5 + panX
    let dy = rect.midY - dh * 0.5 + panY
    ctx.saveGState()
    ctx.clip(to: rect)
    drawImageTopLeft(ctx, img, in: CGRect(x: dx, y: dy, width: dw, height: dh), alpha: alpha)
    ctx.restoreGState()
}

/// Crop a normalized sub-rect (nx, ny, nw, nh in 0..1) of source image and render rounded with drop shadow.
func drawFramedCapture(
    _ ctx: CGContext,
    _ img: CGImage,
    cropNorm: CGRect,
    destRect: CGRect,
    radius: CGFloat = 16.0,
    borderColor: CGColor = rgba(0xFFFFFF, 0.16),
    borderWidth: CGFloat = 1.5,
    shadowBlur: CGFloat = 46.0,
    shadowAlpha: CGFloat = 0.65,
    zoom: CGFloat = 1.0,
    panNormX: CGFloat = 0.0,
    panNormY: CGFloat = 0.0
) {
    let iw = CGFloat(img.width)
    let ih = CGFloat(img.height)
    let cropPx = CGRect(
        x: cropNorm.origin.x * iw,
        y: cropNorm.origin.y * ih,
        width: cropNorm.size.width * iw,
        height: cropNorm.size.height * ih
    )
    guard let cropped = img.cropping(to: cropPx) else { return }

    // 1. Soft cinema drop shadow
    ctx.saveGState()
    ctx.setShadow(offset: CGSize(width: 0, height: 18), blur: shadowBlur, color: rgba(0x000000, shadowAlpha))
    ctx.setFillColor(rgba(0x0B0E17, 1.0))
    ctx.addPath(roundedRectPath(destRect, radius: radius))
    ctx.fillPath()
    ctx.restoreGState()

    // 2. Clipped Retina capture
    ctx.saveGState()
    ctx.addPath(roundedRectPath(destRect, radius: radius))
    ctx.clip()
    drawImageCover(
        ctx,
        cropped,
        in: destRect,
        zoom: zoom,
        panX: panNormX * destRect.width,
        panY: panNormY * destRect.height,
        alpha: 1.0
    )
    ctx.restoreGState()

    // 3. Crisp specular glass rim
    strokeRounded(ctx, destRect, radius: radius, color: borderColor, width: borderWidth)
}

// MARK: - CoreText Typography Helpers

enum FontStyle {
    case regular, medium, semibold, bold, heavy, monoBold, monoMedium
}

var fontCache: [String: CTFont] = [:]

func getFont(_ style: FontStyle, size: CGFloat) -> CTFont {
    let key = "\(style)-\(Int(size * 10))"
    if let f = fontCache[key] { return f }
    let name: String
    switch style {
    case .regular:    name = "SFProDisplay-Regular"
    case .medium:     name = "SFProDisplay-Medium"
    case .semibold:   name = "SFProDisplay-Semibold"
    case .bold:       name = "SFProDisplay-Bold"
    case .heavy:      name = "SFProDisplay-Heavy"
    case .monoBold:   name = "SFMono-Bold"
    case .monoMedium: name = "SFMono-Medium"
    }
    var font = CTFontCreateWithName(name as CFString, size, nil)
    // Fallback to system UI font if PostScript name differs on macOS version
    let actual = CTFontCopyPostScriptName(font) as String
    if actual.lowercased().contains("helvetica") || actual.lowercased().contains("lastresort") {
        let uiType: CTFontUIFontType = (style == .monoBold || style == .monoMedium) ? .userFixedPitch : .system
        let base = CTFontCreateUIFontForLanguage(uiType, size, nil)!
        let weight: CGFloat
        switch style {
        case .regular: weight = 0.0
        case .medium, .monoMedium: weight = 0.23
        case .semibold: weight = 0.30
        case .bold, .monoBold: weight = 0.40
        case .heavy: weight = 0.56
        }
        let traits: [CFString: Any] = [kCTFontWeightTrait: weight]
        let desc = CTFontDescriptorCreateCopyWithAttributes(
            CTFontCopyFontDescriptor(base),
            [kCTFontTraitsAttribute: traits] as CFDictionary
        )
        font = CTFontCreateWithFontDescriptor(desc, size, nil)
    }
    fontCache[key] = font
    return font
}

struct StyledSpan {
    let text: String
    let style: FontStyle
    let size: CGFloat
    let color: CGColor
    let kern: CGFloat
    init(_ text: String, _ style: FontStyle, _ size: CGFloat, _ color: CGColor, kern: CGFloat = -0.5) {
        self.text = text
        self.style = style
        self.size = size
        self.color = color
        self.kern = kern
    }
}

func makeLine(_ spans: [StyledSpan]) -> (CTLine, CGFloat, CGFloat, CGFloat) {
    let attr = NSMutableAttributedString()
    for s in spans {
        let dict: [NSAttributedString.Key: Any] = [
            NSAttributedString.Key(kCTFontAttributeName as String): getFont(s.style, size: s.size),
            NSAttributedString.Key(kCTForegroundColorAttributeName as String): s.color,
            NSAttributedString.Key(kCTKernAttributeName as String): s.kern,
        ]
        attr.append(NSAttributedString(string: s.text, attributes: dict))
    }
    let line = CTLineCreateWithAttributedString(attr)
    var asc: CGFloat = 0, desc: CGFloat = 0, lead: CGFloat = 0
    let width = CGFloat(CTLineGetTypographicBounds(line, &asc, &desc, &lead))
    return (line, width, asc, desc)
}

func drawText(_ ctx: CGContext, _ spans: [StyledSpan], x: CGFloat, y: CGFloat, align: CGFloat = 0.0, alpha: CGFloat = 1.0, shadow: Bool = false) {
    let (line, width, asc, _) = makeLine(spans)
    let drawX = x - width * align
    let baselineY = y + asc
    ctx.saveGState()
    ctx.setAlpha(alpha)
    if shadow {
        ctx.setShadow(offset: CGSize(width: 0, height: 6), blur: 24, color: rgba(0x000000, 0.72))
    }
    // CoreText draws upright in bottom-left coords; undo our top-left flip locally
    ctx.textMatrix = CGAffineTransform(scaleX: 1.0, y: -1.0)
    ctx.textPosition = CGPoint(x: drawX, y: baselineY)
    CTLineDraw(line, ctx)
    ctx.restoreGState()
}

func drawPill(
    _ ctx: CGContext,
    _ spans: [StyledSpan],
    centerX: CGFloat,
    topY: CGFloat,
    padX: CGFloat = 22.0,
    height: CGFloat = 42.0,
    bg: CGColor = rgba(0x0B1020, 0.78),
    border: CGColor = rgba(0xFFFFFF, 0.16),
    alpha: CGFloat = 1.0
) {
    let (line, width, asc, desc) = makeLine(spans)
    let pillW = width + padX * 2
    let rect = CGRect(x: centerX - pillW * 0.5, y: topY, width: pillW, height: height)
    ctx.saveGState()
    ctx.setAlpha(alpha)
    ctx.setShadow(offset: CGSize(width: 0, height: 8), blur: 24, color: rgba(0x000000, 0.55))
    fillRounded(ctx, rect, radius: height * 0.5, color: bg)
    ctx.setShadow(offset: .zero, blur: 0, color: nil)
    strokeRounded(ctx, rect, radius: height * 0.5, color: border, width: 1.0)
    let textH = asc + desc
    let baselineY = rect.minY + (height - textH) * 0.5 + asc
    ctx.textMatrix = CGAffineTransform(scaleX: 1.0, y: -1.0)
    ctx.textPosition = CGPoint(x: rect.minX + padX, y: baselineY)
    CTLineDraw(line, ctx)
    ctx.restoreGState()
}

func drawGlow(_ ctx: CGContext, center: CGPoint, radius: CGFloat, color: CGColor, alpha: CGFloat) {
    ctx.saveGState()
    ctx.setAlpha(alpha)
    let comps = color.components ?? [1, 1, 1, 1]
    let c0 = CGColor(colorSpace: CGColorSpaceCreateDeviceRGB(), components: [comps[0], comps[1], comps[2], 0.55])!
    let c1 = CGColor(colorSpace: CGColorSpaceCreateDeviceRGB(), components: [comps[0], comps[1], comps[2], 0.0])!
    let grad = CGGradient(colorsSpace: CGColorSpaceCreateDeviceRGB(), colors: [c0, c1] as CFArray, locations: [0.0, 1.0])!
    ctx.drawRadialGradient(grad, startCenter: center, startRadius: 0, endCenter: center, endRadius: radius, options: [])
    ctx.restoreGState()
}

// MARK: - Scene Renderers

func drawStudioBackdrop(_ ctx: CGContext, veoFrame: CGImage?, dimAlpha: CGFloat, zoom: CGFloat = 1.0) {
    ctx.setFillColor(rgba(0x05070D, 1.0))
    ctx.fill(CGRect(x: 0, y: 0, width: W, height: H))
    if let img = veoFrame {
        drawImageCover(ctx, img, in: CGRect(x: 0, y: 0, width: W, height: H), zoom: zoom, alpha: 1.0)
    }
    if dimAlpha > 0 {
        ctx.setFillColor(rgba(0x05070E, dimAlpha))
        ctx.fill(CGRect(x: 0, y: 0, width: W, height: H))
    }
}

/// Act 1: 0.00s - 3.20s — The Hook
func renderAct1(_ ctx: CGContext, t: Double, veo: CGImage?) {
    let p = clamp01(t / 3.20)
    let zoom = CGFloat(lerp(1.00, 1.08, easeInOutCubic(p)))
    drawStudioBackdrop(ctx, veoFrame: veo, dimAlpha: 0.34, zoom: zoom)

    // Subtle radial vignette so center text is razor-crisp
    drawGlow(ctx, center: CGPoint(x: 960, y: 540), radius: 740, color: rgba(0x04060C, 1.0), alpha: 0.72)

    // Beat 1: 0.12s - 1.62s — "Slack uses 1.17 GB of RAM."
    if t < 1.68 {
        let fadeIn = easeOutQuint((t - 0.10) / 0.38)
        let fadeOut = 1.0 - easeInOutCubic((t - 1.38) / 0.28)
        let a = CGFloat(fadeIn * fadeOut)
        let yOff = CGFloat(lerp(22.0, 0.0, fadeIn))
        drawGlow(ctx, center: CGPoint(x: 1020, y: 540), radius: 340, color: rgba(0xFF4D6D, 1.0), alpha: a * 0.20)
        drawText(
            ctx,
            [
                StyledSpan("Slack uses ", .semibold, 78, rgba(0xF8FAFC, 0.96), kern: -1.8),
                StyledSpan("1.17 GB", .heavy, 82, rgba(0xFF6B7A, 1.0), kern: -2.0),
                StyledSpan(" of RAM.", .semibold, 78, rgba(0xF8FAFC, 0.96), kern: -1.8),
            ],
            x: 960, y: 492 + yOff, align: 0.5, alpha: a, shadow: true
        )
    }

    // Beat 2: 1.62s - 3.20s — "This one uses 70 MB."
    if t >= 1.56 {
        let fadeIn = easeOutQuint((t - 1.60) / 0.36)
        let fadeOut = 1.0 - easeInOutCubic((t - 2.94) / 0.26)
        let a = CGFloat(fadeIn * fadeOut)
        let yOff = CGFloat(lerp(24.0, 0.0, fadeIn))
        drawGlow(ctx, center: CGPoint(x: 1120, y: 535), radius: 380, color: rgba(0x34D399, 1.0), alpha: a * 0.28)
        drawText(
            ctx,
            [
                StyledSpan("This one uses ", .semibold, 78, rgba(0xF8FAFC, 0.96), kern: -1.8),
                StyledSpan("70 MB.", .heavy, 84, rgba(0x34D399, 1.0), kern: -2.0),
            ],
            x: 960, y: 492 + yOff, align: 0.5, alpha: a, shadow: true
        )
    }
}

/// Act 2: 3.20s - 10.50s — Real Desktop Cold-Start Race (Synced t = 0.00s at 3.50s!)
func renderAct2(_ ctx: CGContext, t: Double, veo: CGImage?, slackFrame: CGImage?, rustFrame: CGImage?) {
    let local = t - 3.20
    let enter = easeOutCubic(local / 0.40)
    let exitFade = 1.0 - easeInOutCubic((t - 10.18) / 0.32)
    let masterA = CGFloat(enter * exitFade)

    drawStudioBackdrop(ctx, veoFrame: veo, dimAlpha: 0.52, zoom: CGFloat(lerp(1.02, 1.06, local / 7.30)))

    // Cold start trigger happens at t = 3.50s (0.30s into Act 2, matching 0.80s in raw clip!)
    let elapsed = max(0.0, t - 3.50)
    let rustReadySec = 0.90
    let slackReadySec = 2.95

    let rustDone = elapsed >= rustReadySec
    let slackDone = elapsed >= slackReadySec
    let rustClock = min(elapsed, rustReadySec)
    let slackClock = min(elapsed, slackReadySec)

    // Subtle cinema drift
    let driftZoom = CGFloat(lerp(1.00, 1.035, easeInOutCubic(local / 7.30)))

    let cardW: CGFloat = 880
    let cardH: CGFloat = 620
    let topY: CGFloat = 198
    let leftRect = CGRect(x: 62, y: topY, width: cardW, height: cardH)
    let rightRect = CGRect(x: 978, y: topY, width: cardW, height: cardH)

    // Crop around the real desktop + window (keeping desktop wallpaper & Dock visible!)
    let cropDesktop = CGRect(x: 0.04, y: 0.02, width: 0.92, height: 0.96)

    ctx.saveGState()
    ctx.setAlpha(masterA)

    // Section eyebrow
    drawText(
        ctx,
        [StyledSpan("COLD START RACE  ·  REAL MACOS DESKTOP (APPLE M4 PRO)", .semibold, 18, rgba(0xCBD5E1, 0.78), kern: 2.0)],
        x: 960, y: 54, align: 0.5
    )

    // Left header bar: Slack.app + Live Stopwatch
    let slackBadgeColor = slackDone ? rgba(0xFBBF24, 1.0) : rgba(0xF87171, 1.0)
    let slackPillBg = slackDone ? rgba(0x451A03, 0.82) : rgba(0x1E1B2E, 0.82)
    drawText(
        ctx,
        [
            StyledSpan("Slack.app", .bold, 28, rgba(0xFFFFFF, 0.95), kern: -0.5),
            StyledSpan("  ·  Electron", .medium, 22, rgba(0x94A3B8, 0.90), kern: -0.2),
        ],
        x: leftRect.minX + 6, y: 126, align: 0.0
    )
    let slackTimerStr = slackDone ? String(format: "%.2fs", slackClock) : String(format: "%.2fs", slackClock)
    let slackTimerRect = CGRect(x: leftRect.maxX - 164, y: 118, width: 164, height: 48)
    fillRounded(ctx, slackTimerRect, radius: 12, color: slackPillBg)
    strokeRounded(ctx, slackTimerRect, radius: 12, color: slackBadgeColor, width: 1.5)
    drawText(
        ctx,
        [StyledSpan(slackTimerStr, .monoBold, 26, slackBadgeColor, kern: 0.0)],
        x: slackTimerRect.midX, y: slackTimerRect.minY + 9, align: 0.5
    )

    // Right header bar: fast_slack + Live Stopwatch (locks emerald at 0.90s!)
    let rustBadgeColor = rustDone ? rgba(0x34D399, 1.0) : rgba(0x93C5FD, 1.0)
    let rustPillBg = rustDone ? rgba(0x064E3B, 0.88) : rgba(0x172554, 0.82)
    drawText(
        ctx,
        [
            StyledSpan("fast_slack", .bold, 28, rgba(0xFFFFFF, 0.98), kern: -0.5),
            StyledSpan("  ·  Native Rust", .medium, 22, rgba(0x34D399, 0.95), kern: -0.2),
        ],
        x: rightRect.minX + 6, y: 126, align: 0.0
    )
    let rustTimerStr = rustDone ? String(format: "%.2fs ✓", rustClock) : String(format: "%.2fs", rustClock)
    let rustTimerRect = CGRect(x: rightRect.maxX - 186, y: 118, width: 186, height: 48)
    fillRounded(ctx, rustTimerRect, radius: 12, color: rustPillBg)
    strokeRounded(ctx, rustTimerRect, radius: 12, color: rustBadgeColor, width: 1.8)
    drawText(
        ctx,
        [StyledSpan(rustTimerStr, .monoBold, 26, rustBadgeColor, kern: 0.0)],
        x: rustTimerRect.midX, y: rustTimerRect.minY + 9, align: 0.5
    )

    // Subtle emerald glow behind fast_slack card when it locks ready!
    if rustDone {
        let pop = easeOutCubic((elapsed - rustReadySec) / 0.35)
        drawGlow(ctx, center: CGPoint(x: rightRect.midX, y: rightRect.midY), radius: 520, color: rgba(0x10B981, 1.0), alpha: CGFloat(pop) * 0.24)
    }

    // Real 60fps desktop captures!
    if let sf = slackFrame {
        drawFramedCapture(
            ctx, sf, cropNorm: cropDesktop, destRect: leftRect, radius: 16,
            borderColor: rgba(0xFFFFFF, 0.16), borderWidth: 1.5,
            zoom: driftZoom
        )
    }
    if let rf = rustFrame {
        let borderCol = rustDone ? rgba(0x34D399, 0.65) : rgba(0xFFFFFF, 0.20)
        drawFramedCapture(
            ctx, rf, cropNorm: cropDesktop, destRect: rightRect, radius: 16,
            borderColor: borderCol, borderWidth: rustDone ? 2.2 : 1.5,
            zoom: driftZoom
        )
    }

    // Sub-status pills right below cards
    let leftStatus = elapsed < 0.05 ? "Launching…" : (elapsed < 1.40 ? "Blank Electron shell…" : (slackDone ? "Fully hydrated in 2.95s  (7 processes)" : "Hydrating JS bundle & UI…"))
    drawText(
        ctx,
        [StyledSpan(leftStatus, .medium, 20, slackDone ? rgba(0xCBD5E1, 0.85) : rgba(0xFCA5A5, 0.92), kern: -0.2)],
        x: leftRect.midX, y: leftRect.maxY + 22, align: 0.5
    )
    let rightStatus = elapsed < 0.05 ? "Launching…" : (rustDone ? "Ready in 0.90s  ·  50ms first paint  ·  3.3× faster" : "Native Metal window painted in 50ms…")
    drawText(
        ctx,
        [StyledSpan(rightStatus, .semibold, 20, rustDone ? rgba(0x34D399, 1.0) : rgba(0x93C5FD, 0.95), kern: -0.2)],
        x: rightRect.midX, y: rightRect.maxY + 22, align: 0.5
    )

    // Bottom hero micro-caption
    let capIn = easeOutCubic((t - 5.60) / 0.45)
    if capIn > 0.01 {
        drawPill(
            ctx,
            [
                StyledSpan("Zero Electron.  ", .semibold, 23, rgba(0xFFFFFF, 0.95), kern: -0.3),
                StyledSpan("Zero WebViews.  ", .semibold, 23, rgba(0xFFFFFF, 0.95), kern: -0.3),
                StyledSpan("Direct Metal GPU.", .bold, 23, rgba(0x34D399, 1.0), kern: -0.3),
            ],
            centerX: 960, topY: 940, padX: 30, height: 54,
            bg: rgba(0x090D1A, 0.84), border: rgba(0xFFFFFF, 0.18), alpha: CGFloat(capIn)
        )
    }

    ctx.restoreGState()
}

/// Act 3: 10.50s - 15.50s — True-to-Life UI Craft (Retina push-in on real fast_slack window)
func renderAct3(_ ctx: CGContext, t: Double, veo: CGImage?, rustFrame: CGImage?) {
    let local = t - 10.50
    let p = clamp01(local / 5.00)
    let enter = easeOutCubic(local / 0.35)
    let exitFade = 1.0 - easeInOutCubic((t - 15.18) / 0.32)
    let masterA = CGFloat(enter * exitFade)

    drawStudioBackdrop(ctx, veoFrame: veo, dimAlpha: 0.44, zoom: CGFloat(lerp(1.04, 1.10, p)))

    ctx.saveGState()
    ctx.setAlpha(masterA)

    // Tight crop on the real fast_slack window inside the 1800x1169 capture (bounds 225,115,1350,890)
    // Aspect ratio of cropped window is 1368 / 905 = 1.512; match destRect aspect so zero chrome is clipped!
    let cropWindow = CGRect(x: 0.120, y: 0.092, width: 0.760, height: 0.775)
    let frameRect = CGRect(x: 286, y: 56, width: 1348, height: 890)

    // Subtle cinema breathing push-in (1.00 -> 1.045) keeping full Slack rail, titlebar, and message feed intact
    let smoothP = easeInOutCubic(p)
    let zoom = CGFloat(lerp(1.00, 1.045, smoothP))
    let panX: CGFloat = 0.0
    let panY: CGFloat = 0.0

    drawGlow(ctx, center: CGPoint(x: 960, y: 500), radius: 760, color: rgba(0x3B82F6, 1.0), alpha: 0.18)

    if let rf = rustFrame {
        drawFramedCapture(
            ctx, rf, cropNorm: cropWindow, destRect: frameRect, radius: 18,
            borderColor: rgba(0xFFFFFF, 0.22), borderWidth: 1.5,
            shadowBlur: 56, shadowAlpha: 0.75,
            zoom: zoom, panNormX: panX, panNormY: panY
        )
    }

    // Crisp lower-third craft pill (product-focused, zero hype)
    let pillIn = easeOutCubic((local - 0.30) / 0.40)
    drawPill(
        ctx,
        [
            StyledSpan("Pixel-faithful UI", .bold, 22, rgba(0xFFFFFF, 0.96), kern: -0.3),
            StyledSpan("   ·   ", .regular, 22, rgba(0x64748B, 0.9), kern: 0),
            StyledSpan("120fps Metal", .bold, 22, rgba(0x60A5FA, 1.0), kern: -0.3),
            StyledSpan("   ·   ", .regular, 22, rgba(0x64748B, 0.9), kern: 0),
            StyledSpan("100% Native Rust", .bold, 22, rgba(0xF59E0B, 1.0), kern: -0.3),
        ],
        centerX: 960, topY: 968, padX: 30, height: 52,
        bg: rgba(0x090D1A, 0.86), border: rgba(0xFFFFFF, 0.20), alpha: CGFloat(pillIn)
    )

    ctx.restoreGState()
}

/// Act 4: 15.50s - 21.00s — Live Two-Client Real-Time DM (Neevash & Deven)
func renderAct4(_ ctx: CGContext, t: Double, veo: CGImage?, dmFrame: CGImage?) {
    let local = t - 15.50
    let p = clamp01(local / 5.50)
    let enter = easeOutCubic(local / 0.35)
    let exitFade = 1.0 - easeInOutCubic((t - 20.68) / 0.32)
    let masterA = CGFloat(enter * exitFade)

    drawStudioBackdrop(ctx, veoFrame: veo, dimAlpha: 0.48, zoom: CGFloat(lerp(1.06, 1.12, p)))

    ctx.saveGState()
    ctx.setAlpha(masterA)

    // Top subtle identity badges for the two real native Rust windows
    drawPill(
        ctx,
        [
            StyledSpan("Neevash", .bold, 21, rgba(0xFFFFFF, 0.96), kern: -0.3),
            StyledSpan("  ·  @neevash", .medium, 19, rgba(0x94A3B8, 0.92), kern: -0.2),
        ],
        centerX: 520, topY: 36, padX: 22, height: 42,
        bg: rgba(0x0C1224, 0.84), border: rgba(0xFFFFFF, 0.18)
    )
    drawPill(
        ctx,
        [
            StyledSpan("Deven", .bold, 21, rgba(0xFFFFFF, 0.96), kern: -0.3),
            StyledSpan("  ·  @d3xvn", .medium, 19, rgba(0x94A3B8, 0.92), kern: -0.2),
        ],
        centerX: 1400, topY: 36, padX: 22, height: 42,
        bg: rgba(0x0C1224, 0.84), border: rgba(0xFFFFFF, 0.18)
    )

    // Crop around both real side-by-side windows (left 45..885, right 915..1755, y 105..1005)
    // Aspect ratio is (0.968 * 1800) / (0.790 * 1169) = 1.886; match destRect aspect cleanly!
    let cropBoth = CGRect(x: 0.016, y: 0.082, width: 0.968, height: 0.790)
    let destRect = CGRect(x: 76, y: 98, width: 1768, height: 850)

    // Gentle subtle breathing drift (zero edge clipping so every word in both windows stays crystal clear!)
    let punch = easeInOutCubic(clamp01((local - 0.8) / 4.2))
    let zoom = CGFloat(lerp(1.00, 1.022, punch))
    let panY: CGFloat = 0.0

    if let df = dmFrame {
        drawFramedCapture(
            ctx, df, cropNorm: cropBoth, destRect: destRect, radius: 16,
            borderColor: rgba(0xFFFFFF, 0.20), borderWidth: 1.5,
            shadowBlur: 50, shadowAlpha: 0.72,
            zoom: zoom, panNormX: 0.0, panNormY: panY
        )
    }

    // Quiet, understated detail — NOT a sales pitch or focal point, just a cool proof it really works!
    let detailIn = easeOutCubic((local - 1.10) / 0.45)
    if detailIn > 0.01 {
        drawPill(
            ctx,
            [
                StyledSpan("Live working chat & calling  ", .medium, 20, rgba(0xE2E8F0, 0.92), kern: -0.2),
                StyledSpan("·  powered by Stream Chat", .regular, 19, rgba(0x94A3B8, 0.88), kern: -0.2),
            ],
            centerX: 960, topY: 974, padX: 26, height: 46,
            bg: rgba(0x080C18, 0.82), border: rgba(0xFFFFFF, 0.14), alpha: CGFloat(detailIn)
        )
    }

    ctx.restoreGState()
}

/// Act 5: 21.00s - 29.50s — Keynote Metrics End Screen (with full 6.5s extended hold: 23.00s -> 29.50s!)
func renderAct5(_ ctx: CGContext, t: Double, veo: CGImage?, keyArt: CGImage) {
    let local = t - 21.00
    let p = clamp01(local / 8.50)
    let enter = easeOutCubic(local / 0.42)

    // Rich blended background: 5K Nano Banana 3 studio key-art + gently breathing Veo 3.1 refractive light
    ctx.setFillColor(rgba(0x04060D, 1.0))
    ctx.fill(CGRect(x: 0, y: 0, width: W, height: H))
    let slowZoom = CGFloat(lerp(1.00, 1.05, p))
    drawImageCover(ctx, keyArt, in: CGRect(x: 0, y: 0, width: W, height: H), zoom: slowZoom, alpha: 0.74)
    if let vf = veo {
        ctx.saveGState()
        ctx.setBlendMode(.screen)
        drawImageCover(ctx, vf, in: CGRect(x: 0, y: 0, width: W, height: H), zoom: slowZoom * 1.04, alpha: 0.36)
        ctx.restoreGState()
    }
    // Deep velvet radial center contrast so every metric pops effortlessly
    ctx.setFillColor(rgba(0x050812, 0.46))
    ctx.fill(CGRect(x: 0, y: 0, width: W, height: H))
    drawGlow(ctx, center: CGPoint(x: 960, y: 520), radius: 820, color: rgba(0x04060E, 1.0), alpha: 0.58)

    ctx.saveGState()
    ctx.setAlpha(CGFloat(enter))

    // Header
    let hdrIn = easeOutQuint(local / 0.45)
    let hdrY = CGFloat(lerp(18.0, 0.0, hdrIn))
    drawText(
        ctx,
        [
            StyledSpan("Slack.app", .semibold, 44, rgba(0x94A3B8, 0.85), kern: -1.0),
            StyledSpan("   vs   ", .regular, 36, rgba(0x64748B, 0.85), kern: -0.5),
            StyledSpan("fast_slack", .heavy, 48, rgba(0xFFFFFF, 1.0), kern: -1.2),
        ],
        x: 960, y: 74 + hdrY, align: 0.5, alpha: CGFloat(hdrIn), shadow: true
    )
    drawText(
        ctx,
        [StyledSpan("MEASURED HEAD-TO-HEAD ON APPLE M4 PRO  ·  NATIVE RUST (GPUI METAL)", .semibold, 16, rgba(0x94A3B8, 0.82), kern: 2.2)],
        x: 960, y: 138 + hdrY, align: 0.5, alpha: CGFloat(hdrIn)
    )

    // 6 Hero Metric Cards (2 rows x 3 cols) — all fully landed by t = 23.00s, held rock-solid for 6.50s!
    struct StatCard {
        let label: String
        let before: String
        let after: String
        let badge: String
        let accent: UInt32
        let delay: Double
    }
    let cards: [StatCard] = [
        StatCard(label: "TOTAL RSS MEMORY",   before: "1,172 MB",  after: "70.5 MB", badge: "16.6× lower",  accent: 0x34D399, delay: 0.25),
        StatCard(label: "PHYSICAL FOOTPRINT", before: "579 MB",    after: "58.0 MB", badge: "10.0× lower",  accent: 0x34D399, delay: 0.45),
        StatCard(label: "COLD START (READY)", before: "2.95 s",    after: "0.90 s",  badge: "3.3× faster",  accent: 0x60A5FA, delay: 0.65),
        StatCard(label: "PROCESSES / THREADS",before: "7 / 131",   after: "1 / 9",   badge: "14.6× fewer",  accent: 0xA78BFA, delay: 0.85),
        StatCard(label: "IDLE CPU USAGE",     before: "2.2%",      after: "0.0%",    badge: "Zero wakeups", accent: 0x34D399, delay: 1.05),
        StatCard(label: "DISK SIZE / WEBVIEWS",before: "273 MB",   after: "20.8 MB", badge: "0 WebViews",   accent: 0xF59E0B, delay: 1.25),
    ]

    let cardW: CGFloat = 532
    let cardH: CGFloat = 248
    let gapX: CGFloat = 34
    let gapY: CGFloat = 30
    let startX: CGFloat = (CGFloat(W) - (cardW * 3 + gapX * 2)) * 0.5
    let startY: CGFloat = 212

    for (idx, c) in cards.enumerated() {
        let col = idx % 3
        let row = idx / 3
        let anim = easeOutQuint((local - c.delay) / 0.52)
        if anim <= 0.001 { continue }

        let yShift = CGFloat(lerp(28.0, 0.0, anim))
        let r = CGRect(
            x: startX + CGFloat(col) * (cardW + gapX),
            y: startY + CGFloat(row) * (cardH + gapY) + yShift,
            width: cardW,
            height: cardH
        )

        ctx.saveGState()
        ctx.setAlpha(CGFloat(anim))

        // Frosted obsidian glass card
        ctx.setShadow(offset: CGSize(width: 0, height: 14), blur: 32, color: rgba(0x000000, 0.60))
        fillRounded(ctx, r, radius: 22, color: rgba(0x0B101E, 0.82))
        ctx.setShadow(offset: .zero, blur: 0, color: nil)
        strokeRounded(ctx, r, radius: 22, color: rgba(0xFFFFFF, 0.14), width: 1.2)

        // Top subtle colored accent highlight line
        let barRect = CGRect(x: r.minX + 26, y: r.minY + 1, width: 88, height: 3)
        fillRounded(ctx, barRect, radius: 1.5, color: rgba(c.accent, 0.90))

        // Label
        drawText(
            ctx,
            [StyledSpan(c.label, .semibold, 16, rgba(0x94A3B8, 0.90), kern: 1.6)],
            x: r.minX + 28, y: r.minY + 28, align: 0.0
        )

        // Badge pill top-right
        let (bLine, bW, bAsc, bDesc) = makeLine([StyledSpan(c.badge, .bold, 15, rgba(c.accent, 1.0), kern: 0.0)])
        let bRect = CGRect(x: r.maxX - bW - 50, y: r.minY + 20, width: bW + 24, height: 32)
        fillRounded(ctx, bRect, radius: 16, color: rgba(c.accent, 0.14))
        strokeRounded(ctx, bRect, radius: 16, color: rgba(c.accent, 0.35), width: 1.0)
        ctx.saveGState()
        ctx.textMatrix = CGAffineTransform(scaleX: 1.0, y: -1.0)
        ctx.textPosition = CGPoint(x: bRect.minX + 12, y: bRect.minY + (32 - (bAsc + bDesc)) * 0.5 + bAsc)
        CTLineDraw(bLine, ctx)
        ctx.restoreGState()

        // Hero After Number
        drawText(
            ctx,
            [StyledSpan(c.after, .heavy, 64, rgba(0xFFFFFF, 1.0), kern: -2.0)],
            x: r.minX + 28, y: r.minY + 86, align: 0.0, shadow: true
        )

        // Before comparison line
        drawText(
            ctx,
            [
                StyledSpan("Slack.app:  ", .medium, 20, rgba(0x64748B, 0.95), kern: -0.2),
                StyledSpan(c.before, .semibold, 22, rgba(0xFF6B7A, 0.92), kern: -0.3),
            ],
            x: r.minX + 28, y: r.maxY - 52, align: 0.0
        )

        ctx.restoreGState()
    }

    // Bottom Closing Wordmark (snaps in right at climax 22.7s -> holds 6.5s through 29.5s!)
    let footIn = easeOutQuint((local - 1.55) / 0.55)
    if footIn > 0.001 {
        let fy = CGFloat(lerp(18.0, 0.0, footIn))
        drawText(
            ctx,
            [
                StyledSpan("fast_slack", .heavy, 44, rgba(0xFFFFFF, 1.0), kern: -1.0),
                StyledSpan("   ·   Native Rust · Zero WebViews", .medium, 26, rgba(0xCBD5E1, 0.90), kern: -0.3),
            ],
            x: 960, y: 806 + fy, align: 0.5, alpha: CGFloat(footIn), shadow: true
        )
        drawText(
            ctx,
            [StyledSpan("Live messaging & voice Huddles powered by Stream", .regular, 20, rgba(0x94A3B8, 0.78), kern: 0.1)],
            x: 960, y: 868 + fy, align: 0.5, alpha: CGFloat(footIn)
        )
        // Subtle glowing divider dot motif
        let dotY = 928 + fy
        fillRounded(ctx, CGRect(x: 960 - 70, y: dotY, width: 140, height: 3), radius: 1.5, color: rgba(0x34D399, 0.55))
    }

    ctx.restoreGState()
}

/// High-impact 1920x1080 Social Poster Thumbnail (for X & LinkedIn preview)
func renderThumbnail(keyArt: CGImage, appFrame: CGImage, outPath: String) {
    let cs = CGColorSpaceCreateDeviceRGB()
    let ctx = CGContext(
        data: nil, width: W, height: H, bitsPerComponent: 8, bytesPerRow: W * 4,
        space: cs, bitmapInfo: CGBitmapInfo.byteOrder32Little.rawValue | CGImageAlphaInfo.premultipliedFirst.rawValue
    )!
    // Flip to top-left origin
    ctx.translateBy(x: 0, y: CGFloat(H))
    ctx.scaleBy(x: 1.0, y: -1.0)

    drawImageCover(ctx, keyArt, in: CGRect(x: 0, y: 0, width: W, height: H), zoom: 1.02, alpha: 0.88)
    ctx.setFillColor(rgba(0x050812, 0.45))
    ctx.fill(CGRect(x: 0, y: 0, width: W, height: H))

    // Left hero typography block
    drawGlow(ctx, center: CGPoint(x: 380, y: 480), radius: 480, color: rgba(0x34D399, 1.0), alpha: 0.18)
    drawPill(
        ctx,
        [StyledSpan("100% NATIVE RUST  ·  ZERO WEBVIEWS", .bold, 17, rgba(0x34D399, 1.0), kern: 1.6)],
        centerX: 292, topY: 162, padX: 22, height: 40,
        bg: rgba(0x064E3B, 0.55), border: rgba(0x34D399, 0.45)
    )
    drawText(ctx, [StyledSpan("1.17 GB", .heavy, 108, rgba(0xFF6B7A, 1.0), kern: -3.0)], x: 96, y: 238, align: 0.0, shadow: true)
    drawText(ctx, [StyledSpan("→ 70 MB.", .heavy, 118, rgba(0x34D399, 1.0), kern: -3.2)], x: 96, y: 356, align: 0.0, shadow: true)
    drawText(ctx, [StyledSpan("Slack rebuilt in", .bold, 50, rgba(0xFFFFFF, 0.96), kern: -1.2)], x: 96, y: 526, align: 0.0, shadow: true)
    drawText(ctx, [StyledSpan("native Rust + Metal.", .bold, 50, rgba(0xCBD5E1, 0.92), kern: -1.2)], x: 96, y: 588, align: 0.0, shadow: true)

    drawText(
        ctx,
        [
            StyledSpan("16.6× less RAM", .bold, 24, rgba(0x34D399, 1.0), kern: -0.3),
            StyledSpan("  ·  3.3× faster launch  ·  0.0% idle CPU", .medium, 24, rgba(0x94A3B8, 0.92), kern: -0.3),
        ],
        x: 96, y: 700, align: 0.0
    )

    // Right: Crisp real Retina fast_slack window framed cleanly (1.512 exact aspect ratio match — zero clipping!)
    let cropWin = CGRect(x: 0.120, y: 0.092, width: 0.760, height: 0.775)
    let winRect = CGRect(x: 744, y: 175, width: 1104, height: 730)
    drawFramedCapture(
        ctx, appFrame, cropNorm: cropWin, destRect: winRect, radius: 18,
        borderColor: rgba(0xFFFFFF, 0.28), borderWidth: 2.0,
        shadowBlur: 60, shadowAlpha: 0.80, zoom: 1.00
    )

    if let cg = ctx.makeImage() {
        savePNG(cg, to: outPath)
    }
}

// MARK: - Main Render Pipeline

let args = CommandLine.arguments
guard args.count >= 3 else {
    fputs("Usage: compose_launch_video <scratch_dir> <thumbnail_out_path>\n", stderr)
    exit(1)
}
let scratch = args[1]
let thumbOut = args[2]

let veoReader   = VideoClipReader(path: "\(scratch)/conformed/veo_loop_60.mp4")
let slackReader = VideoClipReader(path: "\(scratch)/conformed/slack_cold_60.mp4")
let rustReader  = VideoClipReader(path: "\(scratch)/conformed/rust_cold_60.mp4")
let dmReader    = VideoClipReader(path: "\(scratch)/conformed/two_client_60.mp4")
let keyArtImg   = loadImage("\(scratch)/treg_assets/studio_keyart_4k.jpg")

// Render poster thumbnail from a crisp hydrated frame of fast_slack (t=4.0s -> frame 240)
if let heroAppFrame = rustReader.frame(at: 240) {
    renderThumbnail(keyArt: keyArtImg, appFrame: heroAppFrame, outPath: thumbOut)
    fputs("[ok] Rendered 1920x1080 thumbnail -> \(thumbOut)\n", stderr)
}
rustReader.reset()

let cs = CGColorSpaceCreateDeviceRGB()
let bytesPerRow = W * 4
let frameBytes = bytesPerRow * H
let rawBuffer = UnsafeMutableRawPointer.allocate(byteCount: frameBytes, alignment: 64)
defer { rawBuffer.deallocate() }

guard let ctx = CGContext(
    data: rawBuffer,
    width: W,
    height: H,
    bitsPerComponent: 8,
    bytesPerRow: bytesPerRow,
    space: cs,
    bitmapInfo: CGBitmapInfo.byteOrder32Little.rawValue | CGImageAlphaInfo.premultipliedFirst.rawValue
) else {
    fatalError("Failed to create CGContext")
}
// Flip context once to top-left origin
ctx.translateBy(x: 0, y: CGFloat(H))
ctx.scaleBy(x: 1.0, y: -1.0)

let stdoutFD = FileHandle.standardOutput.fileDescriptor

for f in 0..<TOTAL_FRAMES {
    autoreleasepool {
        let t = Double(f) / FPS
        let veoImg = veoReader.frame(at: f)

        if t < 3.20 {
            renderAct1(ctx, t: t, veo: veoImg)
        } else if t < 10.50 {
            // Both raw clips launch at 0.80s; align 0.50s of raw clip to t=3.20s so launch hits at t=3.50s!
            let clipIdx = max(0, Int(round((t - 3.20 + 0.50) * FPS)))
            let sImg = slackReader.frame(at: clipIdx)
            let rImg = rustReader.frame(at: clipIdx)
            renderAct2(ctx, t: t, veo: veoImg, slackFrame: sImg, rustFrame: rImg)
        } else if t < 15.50 {
            // Show crisp hydrated fast_slack window from t=3.0s -> 8.0s of raw_rust_cold
            let clipIdx = max(0, Int(round((t - 10.50 + 3.00) * FPS)))
            let rImg = rustReader.frame(at: clipIdx)
            renderAct3(ctx, t: t, veo: veoImg, rustFrame: rImg)
        } else if t < 21.00 {
            // Show real live 2-client DM from t=0.80s -> 6.30s (captures both messages + both reactions live!)
            let clipIdx = max(0, Int(round((t - 15.50 + 0.80) * FPS)))
            let dImg = dmReader.frame(at: clipIdx)
            renderAct4(ctx, t: t, veo: veoImg, dmFrame: dImg)
        } else {
            renderAct5(ctx, t: t, veo: veoImg, keyArt: keyArtImg)
        }

        // Write raw BGRA frame directly to stdout -> ffmpeg stdin
        var written = 0
        while written < frameBytes {
            let n = Darwin.write(stdoutFD, rawBuffer.advanced(by: written), frameBytes - written)
            if n <= 0 { fatalError("Broken pipe writing frame \(f)") }
            written += n
        }

        if f % 300 == 0 {
            fputs("[render] frame \(f)/\(TOTAL_FRAMES) (t=\(String(format: "%.1f", t))s)\n", stderr)
        }
    }
}
fputs("[done] Rendered all \(TOTAL_FRAMES) frames (29.50s @ 60fps)\n", stderr)

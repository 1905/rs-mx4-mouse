#!/usr/bin/env swift
import AppKit
import CoreGraphics
import Foundation

guard CommandLine.arguments.count == 2 else {
    fputs("Usage: generate-icon.swift <output-iconset-dir>\n", stderr)
    exit(2)
}

let outDir = CommandLine.arguments[1]
try FileManager.default.createDirectory(atPath: outDir, withIntermediateDirectories: true)

func renderIcon(size px: Int) -> NSBitmapImageRep {
    let s = CGFloat(px)
    let rep = NSBitmapImageRep(
        bitmapDataPlanes: nil,
        pixelsWide: px,
        pixelsHigh: px,
        bitsPerSample: 8,
        samplesPerPixel: 4,
        hasAlpha: true,
        isPlanar: false,
        colorSpaceName: .deviceRGB,
        bytesPerRow: 0,
        bitsPerPixel: 0
    )!
    rep.size = NSSize(width: s, height: s)

    NSGraphicsContext.saveGraphicsState()
    let nsCtx = NSGraphicsContext(bitmapImageRep: rep)!
    NSGraphicsContext.current = nsCtx
    let ctx = nsCtx.cgContext
    ctx.setAllowsAntialiasing(true)
    ctx.setShouldAntialias(true)
    ctx.interpolationQuality = .high
    ctx.clear(CGRect(x: 0, y: 0, width: s, height: s))

    // Apple HIG squircle card (~80.5% canvas)
    let inset = s * (100.0 / 1024.0)
    let cardRect = CGRect(x: inset, y: inset, width: s - inset * 2.0, height: s - inset * 2.0)
    let cornerRadius = cardRect.width * 0.2237
    let cardPath = CGPath(
        roundedRect: cardRect,
        cornerWidth: cornerRadius,
        cornerHeight: cornerRadius,
        transform: nil
    )

    // Drop shadow
    ctx.saveGState()
    ctx.setShadow(
        offset: CGSize(width: 0, height: -s * 0.018),
        blur: s * 0.042,
        color: CGColor(red: 0, green: 0, blue: 0, alpha: 0.36)
    )
    ctx.addPath(cardPath)
    ctx.setFillColor(CGColor(red: 0.14, green: 0.16, blue: 0.19, alpha: 1.0))
    ctx.fillPath()
    ctx.restoreGState()

    // Gradient charcoal-graphite squircle fill
    ctx.saveGState()
    ctx.addPath(cardPath)
    ctx.clip()

    let colorSpace = CGColorSpaceCreateDeviceRGB()
    let gradColors = [
        CGColor(red: 0.22, green: 0.25, blue: 0.29, alpha: 1.0),
        CGColor(red: 0.14, green: 0.16, blue: 0.19, alpha: 1.0),
        CGColor(red: 0.09, green: 0.10, blue: 0.13, alpha: 1.0),
    ] as CFArray
    let grad = CGGradient(colorsSpace: colorSpace, colors: gradColors, locations: [0.0, 0.52, 1.0])!
    ctx.drawLinearGradient(
        grad,
        start: CGPoint(x: s / 2.0, y: cardRect.maxY),
        end: CGPoint(x: s / 2.0, y: cardRect.minY),
        options: []
    )

    // Subtle specular border
    let strokeInset = max(1.0, s * 0.004)
    let innerRect = cardRect.insetBy(dx: strokeInset, dy: strokeInset)
    let innerPath = CGPath(
        roundedRect: innerRect,
        cornerWidth: max(1.0, cornerRadius - strokeInset),
        cornerHeight: max(1.0, cornerRadius - strokeInset),
        transform: nil
    )
    ctx.addPath(innerPath)
    ctx.setStrokeColor(CGColor(red: 1.0, green: 1.0, blue: 1.0, alpha: 0.15))
    ctx.setLineWidth(max(1.0, s * 0.007))
    ctx.strokePath()

    // Crisp geometric MX Master 4 silhouette centered inside card
    let mouseW = cardRect.width * 0.44
    let mouseH = cardRect.height * 0.64
    let mouseRect = CGRect(
        x: cardRect.midX - mouseW / 2.0,
        y: cardRect.midY - mouseH / 2.0,
        width: mouseW,
        height: mouseH
    )
    let mousePath = CGPath(
        roundedRect: mouseRect,
        cornerWidth: mouseW * 0.48,
        cornerHeight: mouseW * 0.48,
        transform: nil
    )

    ctx.saveGState()
    ctx.setShadow(
        offset: CGSize(width: 0, height: -s * 0.014),
        blur: s * 0.03,
        color: CGColor(red: 0, green: 0, blue: 0, alpha: 0.45)
    )
    ctx.addPath(mousePath)
    ctx.setStrokeColor(CGColor(red: 0.95, green: 0.96, blue: 0.98, alpha: 1.0))
    ctx.setLineWidth(max(1.5, s * 0.044))
    ctx.strokePath()
    ctx.restoreGState()

    // MagSpeed scroll wheel capsule
    let wheelW = mouseW * 0.16
    let wheelH = mouseH * 0.22
    let wheelRect = CGRect(
        x: cardRect.midX - wheelW / 2.0,
        y: mouseRect.maxY - mouseH * 0.34,
        width: wheelW,
        height: wheelH
    )
    let wheelPath = CGPath(
        roundedRect: wheelRect,
        cornerWidth: wheelW / 2.0,
        cornerHeight: wheelW / 2.0,
        transform: nil
    )
    ctx.addPath(wheelPath)
    ctx.setFillColor(CGColor(red: 0.23, green: 0.82, blue: 0.42, alpha: 1.0)) // emerald #3ad26a
    ctx.fillPath()

    // Subtle thumb haptic accent bar on left contour
    let thumbW = max(1.5, s * 0.036)
    let thumbH = mouseH * 0.24
    let thumbRect = CGRect(
        x: mouseRect.minX - thumbW * 0.85,
        y: mouseRect.midY - thumbH * 0.5,
        width: thumbW,
        height: thumbH
    )
    let thumbPath = CGPath(
        roundedRect: thumbRect,
        cornerWidth: thumbW / 2.0,
        cornerHeight: thumbW / 2.0,
        transform: nil
    )
    ctx.addPath(thumbPath)
    ctx.setFillColor(CGColor(red: 0.23, green: 0.82, blue: 0.42, alpha: 0.92))
    ctx.fillPath()

    ctx.restoreGState()
    NSGraphicsContext.restoreGraphicsState()
    return rep
}

let sizes: [(String, Int)] = [
    ("icon_16x16.png", 16),
    ("icon_16x16@2x.png", 32),
    ("icon_32x32.png", 32),
    ("icon_32x32@2x.png", 64),
    ("icon_128x128.png", 128),
    ("icon_128x128@2x.png", 256),
    ("icon_256x256.png", 256),
    ("icon_256x256@2x.png", 512),
    ("icon_512x512.png", 512),
    ("icon_512x512@2x.png", 1024),
]

for (name, px) in sizes {
    let rep = renderIcon(size: px)
    guard let data = rep.representation(using: .png, properties: [:]) else {
        fputs("Failed to encode \(name)\n", stderr)
        exit(1)
    }
    let url = URL(fileURLWithPath: outDir).appendingPathComponent(name)
    try data.write(to: url)
}

print("Generated \(sizes.count) iconset PNGs in \(outDir)")

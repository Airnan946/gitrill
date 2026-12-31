// Render the branch mark directly at each native icon resolution.
import AppKit
// swift scripts/icon.swift <AppIcon.iconset | crates/gitrill-app/assets/gitrill.ico>
let output = URL(fileURLWithPath: CommandLine.arguments[1])

func render(_ n: Int) -> Data {
    let rep = NSBitmapImageRep(bitmapDataPlanes:nil,pixelsWide:n,pixelsHigh:n,bitsPerSample:8,samplesPerPixel:4,hasAlpha:true,isPlanar:false,colorSpaceName:.deviceRGB,bytesPerRow:0,bitsPerPixel:0)!
    NSGraphicsContext.saveGraphicsState()
    NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep:rep)!
    let transform = NSAffineTransform()
    transform.scale(by: CGFloat(n)/1024)
    transform.concat()
    let surface = NSBezierPath(roundedRect:NSRect(x:94,y:94,width:836,height:836),xRadius:187,yRadius:187)
    let blue = NSColor(srgbRed:0.12,green:0.31,blue:0.86,alpha:1)
    NSGradient(starting:blue,ending:NSColor(srgbRed:0.25,green:0.59,blue:1,alpha:1))!.draw(in:surface,angle:70)
    let line = NSBezierPath()
    line.move(to:NSPoint(x:380,y:295))
    line.line(to:NSPoint(x:380,y:730))
    line.move(to:NSPoint(x:380,y:350))
    line.curve(to:NSPoint(x:659,y:618),controlPoint1:NSPoint(x:380,y:520),controlPoint2:NSPoint(x:659,y:400))
    line.lineWidth=64
    NSColor.white.setStroke()
    line.stroke()
    for (x,y) in [(380,730),(380,295),(659,651)] {
        let node=NSBezierPath(ovalIn:NSRect(x:x-94,y:y-94,width:188,height:188))
        NSColor.white.setFill()
        node.fill()
        blue.setFill()
        NSBezierPath(ovalIn:NSRect(x:x-39,y:y-39,width:78,height:78)).fill()
    }
    NSGraphicsContext.restoreGraphicsState()
    return rep.representation(using: .png, properties: [:])!
}

if output.pathExtension == "ico" {
    // ICO directory entries point to complete transparent PNGs. A zero side means 256.
    let sizes = [16, 20, 24, 28, 32, 40, 48, 56, 64, 80, 96, 128, 256]
    var directory = Data()
    var images = Data()
    func append<T: FixedWidthInteger>(_ value: T) {
        withUnsafeBytes(of: value.littleEndian) { directory.append(contentsOf: $0) }
    }
    append(UInt16(0))
    append(UInt16(1))
    append(UInt16(sizes.count))
    for size in sizes {
        let png = render(size)
        let side = UInt8(truncatingIfNeeded: size)
        directory.append(contentsOf: [side, side, 0, 0])
        append(UInt16(1))
        append(UInt16(32))
        append(UInt32(png.count))
        append(UInt32(6 + 16 * sizes.count + images.count))
        images.append(png)
    }
    try (directory + images).write(to: output)
} else {
    for size in [16, 32, 128, 256, 512] {
        for scale in [1, 2] {
            let name = "icon_\(size)x\(size)" + (scale == 2 ? "@2x" : "") + ".png"
            try render(size * scale).write(to: output.appendingPathComponent(name))
        }
    }
}

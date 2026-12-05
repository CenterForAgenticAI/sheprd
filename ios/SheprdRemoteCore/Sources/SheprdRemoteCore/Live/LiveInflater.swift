import Foundation
import zlib

/// Inflates the binary frames of a live socket opened with
/// `?compress=deflate` (`docs/ios-app-plan.md`, "The v2 wire, exactly").
/// The daemon writes all of one socket's frames as a single raw DEFLATE
/// stream, each ending in a sync flush, so one inflater per socket reads
/// every frame whole as it arrives, in order. A frame it cannot read
/// leaves the stream broken: the socket must close.
public final class LiveInflater {
    /// The most one frame may inflate to, well above the largest chat
    /// snapshot the daemon sends.
    public static let maxMessageBytes = 64 << 20

    /// Allocated once, since zlib's state points back at it.
    private let stream: UnsafeMutablePointer<z_stream>

    public init() throws(LiveInflateError) {
        stream = .allocate(capacity: 1)
        stream.initialize(to: z_stream())
        let status = inflateInit2_(stream, -MAX_WBITS, ZLIB_VERSION, Int32(MemoryLayout<z_stream>.size))
        guard status == Z_OK else {
            stream.deinitialize(count: 1)
            stream.deallocate()
            throw .zlib(status)
        }
    }

    deinit {
        inflateEnd(stream)
        stream.deinitialize(count: 1)
        stream.deallocate()
    }

    /// The message `frame` carries.
    public func inflate(_ frame: Data) throws(LiveInflateError) -> Data {
        var message = Data()
        var chunk = [UInt8](repeating: 0, count: 64 << 10)
        var input = [UInt8](frame)
        let status = input.withUnsafeMutableBufferPointer { input -> Int32 in
            stream.pointee.next_in = input.baseAddress
            stream.pointee.avail_in = uInt(input.count)
            defer {
                stream.pointee.next_in = nil
                stream.pointee.avail_in = 0
            }
            while true {
                let (status, produced) = chunk.withUnsafeMutableBufferPointer { output in
                    stream.pointee.next_out = output.baseAddress
                    stream.pointee.avail_out = uInt(output.count)
                    let status = zlib.inflate(stream, Z_SYNC_FLUSH)
                    return (status, output.count - Int(stream.pointee.avail_out))
                }
                message.append(contentsOf: chunk[..<produced])
                if message.count > Self.maxMessageBytes { return Z_MEM_ERROR }
                switch status {
                case Z_OK:
                    // A full chunk may leave more to come out.
                    if stream.pointee.avail_in == 0, produced < chunk.count { return Z_OK }
                case Z_BUF_ERROR where stream.pointee.avail_in == 0:
                    // Nothing left to read or write.
                    return Z_OK
                case Z_STREAM_END:
                    // The daemon never ends the stream; later frames
                    // could not be read.
                    return Z_STREAM_END
                default:
                    return status
                }
            }
        }
        guard status == Z_OK else { throw .zlib(status) }
        return message
    }
}

/// Why a frame could not be inflated: zlib's status.
public enum LiveInflateError: Error, Equatable {
    case zlib(Int32)
}

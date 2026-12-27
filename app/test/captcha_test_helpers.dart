import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

final Map<(int, int), String> _pngCache = {};

/// 生成最小合法 PNG（纯色 RGBA）并返回 data URI，尺寸可控便于验证坐标换算。
String captchaPngDataUri(int width, int height) {
  return _pngCache.putIfAbsent((width, height), () {
    return 'data:image/png;base64,${base64Encode(makeTestPng(width, height))}';
  });
}

Uint8List makeTestPng(int width, int height) {
  final row = Uint8List(1 + width * 4); // filter=0 + RGBA 全 0
  final raw = BytesBuilder();
  for (var y = 0; y < height; y++) {
    raw.add(row);
  }
  final compressed = ZLibCodec().encode(raw.toBytes());
  final ihdr = <int>[
    ..._u32(width),
    ..._u32(height),
    8, // bit depth
    6, // color type RGBA
    0, 0, 0, // compression, filter, interlace
  ];
  return Uint8List.fromList([
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A,
    ..._chunk('IHDR', ihdr),
    ..._chunk('IDAT', compressed),
    ..._chunk('IEND', const []),
  ]);
}

final List<int> _crcTable = List<int>.generate(256, (n) {
  var c = n;
  for (var k = 0; k < 8; k++) {
    c = (c & 1) != 0 ? 0xEDB88320 ^ (c >> 1) : c >> 1;
  }
  return c;
});

int _crc32(List<int> bytes) {
  var c = 0xFFFFFFFF;
  for (final b in bytes) {
    c = _crcTable[(c ^ b) & 0xFF] ^ (c >> 8);
  }
  return (c ^ 0xFFFFFFFF) & 0xFFFFFFFF;
}

List<int> _u32(int value) => [
      (value >> 24) & 0xFF,
      (value >> 16) & 0xFF,
      (value >> 8) & 0xFF,
      value & 0xFF,
    ];

List<int> _chunk(String type, List<int> data) {
  final body = [...type.codeUnits, ...data];
  return [..._u32(data.length), ...body, ..._u32(_crc32(body))];
}

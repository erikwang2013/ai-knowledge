import 'dart:convert';

import 'package:ai_knowledge/core/copyright.dart';
import 'package:flutter_test/flutter_test.dart';

int _fnv1a(List<int> bytes) {
  var h = 0xcbf29ce484222325;
  for (final b in bytes) {
    h ^= b;
    h = (h * 0x100000001b3) & 0xffffffffffffffff;
  }
  return h;
}

void main() {
  test('embedded watermark decodes to expected marker hash', () {
    final bytes = utf8.encode(copyrightNotice());
    expect(bytes.length, 60);
    expect(_fnv1a(bytes), 0x0d2eba24feaa137b);
  });
}

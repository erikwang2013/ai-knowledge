import 'dart:convert';

const int _xorKey = 0x5A;
const List<int> _encoded = <int>[25, 53, 42, 35, 40, 51, 61, 50, 46, 122, 114, 57, 115, 122, 104, 106, 104, 108, 122, 63, 40, 51, 49, 122, 102, 63, 40, 51, 49, 26, 63, 40, 51, 49, 116, 34, 35, 32, 100, 122, 184, 218, 206, 122, 50, 46, 46, 42, 41, 96, 117, 117, 63, 40, 51, 49, 116, 34, 35, 32];

String copyrightNotice() {
  return utf8.decode(_encoded.map((b) => b ^ _xorKey).toList());
}

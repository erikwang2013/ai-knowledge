import 'dart:typed_data';

import 'package:ai_knowledge/core/aether_upload.dart';
import 'package:ai_knowledge/features/kb/file_picker_service.dart';
import 'package:file_picker/file_picker.dart';
import 'package:flutter_test/flutter_test.dart';

final class _FakePlatformFile extends PlatformFile {
  _FakePlatformFile(this.name, {this.size});

  @override
  final String name;
  final int? size;
  int readAsBytesCalls = 0;

  @override
  Uri get uri => Uri(scheme: 'fake', path: name);

  @override
  Never get xFile => throw UnimplementedError();

  @override
  int? lengthSync() => size;

  @override
  Future<int?> length() async => size;

  @override
  Future<Uint8List> readAsBytes() async {
    readAsBytesCalls++;
    return Uint8List.fromList(const [1, 2, 3, 4]);
  }

  @override
  Stream<Uint8List> readAsByteStream() async* {
    yield Uint8List.fromList(const [1, 2, 3, 4]);
  }
}

class _FakePickerPlatform extends FilePickerPlatform {
  PlatformFile? next;
  int pickCalls = 0;
  FileType? lastType;
  List<String>? lastAllowedExtensions;

  @override
  Future<PlatformFile?> pickFile({
    String? dialogTitle,
    String? initialDirectory,
    FileType type = FileType.any,
    List<String>? allowedExtensions,
    Function(FilePickerStatus)? onFileLoading,
    int compressionQuality = 0,
    AndroidOptions androidOptions = const AndroidOptions(),
    DarwinOptions darwinOptions = const DarwinOptions(),
    WindowsOptions windowsOptions = const WindowsOptions(),
    LinuxOptions linuxOptions = const LinuxOptions(),
    WebOptions webOptions = const WebOptions(),
  }) async {
    pickCalls++;
    lastType = type;
    lastAllowedExtensions = allowedExtensions;
    return next;
  }
}

void main() {
  group('DefaultFilePickerService', () {
    late _FakePickerPlatform platform;
    late FilePickerPlatform original;
    const service = DefaultFilePickerService();

    setUp(() {
      original = FilePickerPlatform.instance;
      platform = _FakePickerPlatform();
      FilePickerPlatform.instance = platform;
    });

    tearDown(() {
      FilePickerPlatform.instance = original;
    });

    test('requests whitelist and validates metadata before reading bytes', () async {
      final tooBig = _FakePlatformFile('big.pdf', size: kUploadMaxBytes + 1);
      platform.next = tooBig;
      await expectLater(
        service.pickFile(),
        throwsA(
          isA<UploadException>()
              .having((e) => e.message, 'message', contains('50 MB')),
        ),
      );
      expect(tooBig.readAsBytesCalls, 0);
      expect(platform.lastType, FileType.custom);
      expect(platform.lastAllowedExtensions!.toSet(), kUploadAllowedExtensions);

      final badExt = _FakePlatformFile('evil.exe', size: 3);
      platform.next = badExt;
      await expectLater(
        service.pickFile(),
        throwsA(
          isA<UploadException>()
              .having((e) => e.message, 'message', contains('不支持的文件类型')),
        ),
      );
      expect(badExt.readAsBytesCalls, 0);

      final empty = _FakePlatformFile('empty.txt', size: 0);
      platform.next = empty;
      await expectLater(
        service.pickFile(),
        throwsA(
          isA<UploadException>()
              .having((e) => e.message, 'message', contains('文件内容为空')),
        ),
      );
      expect(empty.readAsBytesCalls, 0);
    });

    test('reads bytes only after metadata passes', () async {
      final ok = _FakePlatformFile('手册.md', size: 4);
      platform.next = ok;
      final picked = await service.pickFile();
      expect(picked, isNotNull);
      expect(picked!.name, '手册.md');
      expect(picked.bytes, [1, 2, 3, 4]);
      expect(ok.readAsBytesCalls, 1);

      final unknownSize = _FakePlatformFile('no-size.pdf');
      platform.next = unknownSize;
      final picked2 = await service.pickFile();
      expect(picked2, isNotNull);
      expect(unknownSize.readAsBytesCalls, 1);

      platform.next = null;
      expect(await service.pickFile(), isNull);
    });
  });
}

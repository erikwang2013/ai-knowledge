import 'dart:typed_data';

import 'package:file_picker/file_picker.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../core/aether_upload.dart';

class PickedFile {
  const PickedFile({required this.name, required this.bytes});

  final String name;
  final Uint8List bytes;
}

abstract class FilePickerService {
  Future<PickedFile?> pickFile();
}

class DefaultFilePickerService implements FilePickerService {
  const DefaultFilePickerService();

  @override
  Future<PickedFile?> pickFile() async {
    final picked = await FilePicker.pickFile(
      type: FileType.custom,
      allowedExtensions: kUploadAllowedExtensions.toList(),
    );
    if (picked == null) return null;
    // 先按元数据拦截，避免超大文件在 readAsBytes 时 OOM。
    final size = picked.lengthSync() ?? await picked.length();
    validateUploadMetadata(picked.name, size: size);
    final bytes = await picked.readAsBytes();
    validateUploadMetadata(picked.name, size: bytes.length);
    return PickedFile(name: picked.name, bytes: bytes);
  }
}

final filePickerServiceProvider = Provider<FilePickerService>(
  (ref) => const DefaultFilePickerService(),
);

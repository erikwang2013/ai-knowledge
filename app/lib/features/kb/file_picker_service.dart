import 'dart:typed_data';

import 'package:file_picker/file_picker.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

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
    final picked = await FilePicker.pickFile();
    if (picked == null) return null;
    final bytes = await picked.readAsBytes();
    return PickedFile(name: picked.name, bytes: bytes);
  }
}

final filePickerServiceProvider = Provider<FilePickerService>(
  (ref) => const DefaultFilePickerService(),
);

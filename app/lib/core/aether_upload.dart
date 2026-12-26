import 'dart:typed_data';

import 'package:crypto/crypto.dart';
import 'package:dio/dio.dart';

import 'api_client.dart';

const int kUploadMaxBytes = 50 * 1024 * 1024;

const Set<String> kUploadAllowedExtensions = {
  'pdf',
  'docx',
  'xlsx',
  'pptx',
  'md',
  'markdown',
  'txt',
  'html',
  'htm',
  'csv',
};

/// 上传前置校验或协议异常；message 面向用户，可直接展示。
class UploadException implements Exception {
  const UploadException(this.message);

  final String message;

  @override
  String toString() => message;
}

class UploadResult {
  const UploadResult({
    required this.resourceKey,
    required this.filename,
    required this.mime,
    required this.size,
    this.instant = false,
  });

  final String resourceKey;
  final String filename;
  final String mime;
  final int size;
  final bool instant;
}

String uploadExtensionOf(String fileName) {
  final dot = fileName.lastIndexOf('.');
  if (dot < 0 || dot == fileName.length - 1) return '';
  return fileName.substring(dot + 1).toLowerCase();
}

String mimeForFileName(String fileName) {
  switch (uploadExtensionOf(fileName)) {
    case 'pdf':
      return 'application/pdf';
    case 'docx':
      return 'application/vnd.openxmlformats-officedocument.wordprocessingml.document';
    case 'xlsx':
      return 'application/vnd.openxmlformats-officedocument.spreadsheetml.sheet';
    case 'pptx':
      return 'application/vnd.openxmlformats-officedocument.presentationml.presentation';
    case 'md':
    case 'markdown':
      return 'text/markdown';
    case 'txt':
      return 'text/plain';
    case 'html':
    case 'htm':
      return 'text/html';
    case 'csv':
      return 'text/csv';
    default:
      return 'application/octet-stream';
  }
}

/// 无需读取文件内容的前置校验；[size] 为 null 时只校验扩展名。
void validateUploadMetadata(
  String fileName, {
  int? size,
  int maxBytes = kUploadMaxBytes,
}) {
  final ext = uploadExtensionOf(fileName);
  if (!kUploadAllowedExtensions.contains(ext)) {
    throw const UploadException(
      '不支持的文件类型，仅支持 pdf、docx、xlsx、pptx、md、markdown、txt、html、htm、csv',
    );
  }
  if (size == null) return;
  if (size <= 0) {
    throw const UploadException('文件内容为空，无法上传');
  }
  if (size > maxBytes) {
    final mb = maxBytes ~/ (1024 * 1024);
    throw UploadException('文件大小不能超过 $mb MB');
  }
}

void validateUploadFile(
  String fileName,
  Uint8List bytes, {
  int maxBytes = kUploadMaxBytes,
}) => validateUploadMetadata(fileName, size: bytes.length, maxBytes: maxBytes);

/// aetherupload 2.0/3.x 分片协议客户端：preprocess 判秒传 → 逐片上传 → 返回 saved_path。
class AetherUploadClient {
  AetherUploadClient({required this.api, this.maxBytes = kUploadMaxBytes});

  final ApiClient api;
  final int maxBytes;

  Future<UploadResult> upload({
    required String fileName,
    required Uint8List bytes,
    required String kbId,
    void Function(int sent, int total)? onProgress,
  }) async {
    validateUploadFile(fileName, bytes, maxBytes: maxBytes);
    final hash = md5.convert(bytes).toString();
    final mime = mimeForFileName(fileName);
    final ext = uploadExtensionOf(fileName);

    final preForm = FormData();
    preForm.fields
      ..add(MapEntry('kb_id', kbId))
      ..add(MapEntry('resource_name', fileName))
      ..add(MapEntry('resource_size', '${bytes.length}'))
      ..add(MapEntry('resource_hash', hash))
      ..add(MapEntry('locale', 'zh'));
    final pre = _asMap(
      await api.postMultipart('/api/v1/app/kb-upload/preprocess', preForm),
    );
    final instantPath = _str(pre['saved_path']);
    if (instantPath.isNotEmpty) {
      onProgress?.call(bytes.length, bytes.length);
      return UploadResult(
        resourceKey: instantPath,
        filename: fileName,
        mime: mime,
        size: bytes.length,
        instant: true,
      );
    }

    final chunkSize = _asInt(pre['chunk_size']);
    if (chunkSize <= 0) {
      throw const UploadException('上传失败：服务端未返回有效的分片大小');
    }
    final tempBase = _str(pre['resource_temp_base_name']);
    final chunkExt = _str(pre['resource_ext']);
    final subdir = _str(pre['group_sub_dir']);
    final total = (bytes.length + chunkSize - 1) ~/ chunkSize;

    for (var index = 1; index <= total; index++) {
      final start = (index - 1) * chunkSize;
      final end = start + chunkSize < bytes.length ? start + chunkSize : bytes.length;
      final slice = Uint8List.sublistView(bytes, start, end);
      final form = FormData();
      form.fields
        ..add(MapEntry('kb_id', kbId))
        ..add(MapEntry('chunk_index', '$index'))
        ..add(MapEntry('chunk_total', '$total'))
        ..add(MapEntry('resource_temp_basename', tempBase))
        ..add(MapEntry('resource_ext', chunkExt.isEmpty ? ext : chunkExt))
        ..add(MapEntry('group_subdir', subdir))
        ..add(MapEntry('resource_hash', hash))
        ..add(MapEntry('locale', 'zh'));
      form.files.add(MapEntry(
        'resource_chunk',
        MultipartFile.fromBytes(slice, filename: 'blob'),
      ));
      final reply = _asMap(
        await api.postMultipart('/api/v1/app/kb-upload/chunk', form),
      );
      onProgress?.call(end, bytes.length);
      final savedPath = _str(reply['saved_path']);
      if (savedPath.isNotEmpty) {
        return UploadResult(
          resourceKey: savedPath,
          filename: fileName,
          mime: mime,
          size: bytes.length,
        );
      }
    }
    throw const UploadException('上传失败：服务端未返回保存路径，请重试');
  }

  Map<String, dynamic> _asMap(Object? data) {
    if (data is Map) return Map<String, dynamic>.from(data);
    throw const UploadException('上传失败：服务端响应格式异常');
  }

  String _str(Object? value) => value is String ? value : '';
}

int _asInt(Object? value) {
  if (value is num) return value.toInt();
  if (value is String) return int.tryParse(value.trim()) ?? 0;
  return 0;
}

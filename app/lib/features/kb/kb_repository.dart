import 'dart:typed_data';

import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../core/aether_upload.dart';
import '../../core/api_client.dart';
import 'models.dart';

const _badResponse = ApiException(500, null, '响应格式异常');

Map<String, dynamic> _map(Object? data) {
  if (data is Map) return Map<String, dynamic>.from(data);
  throw _badResponse;
}

List<Map<String, dynamic>> _mapList(Object? data) {
  if (data is! List) throw _badResponse;
  return [
    for (final item in data)
      if (item is Map) Map<String, dynamic>.from(item),
  ];
}

String kbErrorMessage(Object error) {
  if (error is UploadException) return error.message;
  if (error is ApiException) {
    switch (error.err) {
      case 'org.role_denied':
        return '只有组织管理员可以执行此操作';
      case 'kb.not_found':
        return '知识库不存在';
      case 'doc.not_found':
        return '文档不存在';
      case 'kb.duplicate_document':
        return '知识库中已存在相同内容的文档';
      case 'kb.confirm_mismatch':
        return '确认名称与知识库名称不一致';
      case 'kb.embedding_model_invalid':
        return '嵌入模型不存在或不可用';
      case 'doc.not_ready':
        return '只有失败状态的文档可以重试';
      case 'doc.unsupported_type':
        return '不支持的文档类型';
      case 'payload_too_large':
        return '文件超过大小限制';
    }
    return error.msg.isNotEmpty ? error.msg : '请求失败 (${error.code})';
  }
  return '网络错误，请检查网络后重试';
}

abstract class KbRepository {
  Future<List<ModelInfo>> fetchModels(String orgId);

  Future<List<KbInfo>> listKbs(String orgId);

  Future<KbInfo> createKb({
    required String orgId,
    required String name,
    String? description,
    required String embeddingModelId,
  });

  Future<KbInfo> getKb(String kbId);

  Future<KbInfo> updateKb(String kbId, {String? name, String? description});

  Future<void> deleteKb(String kbId, {required String confirmName});

  Future<int> reindexKb(String kbId);

  Future<KbDocumentPage> listDocuments(
    String kbId, {
    int page = 1,
    int size = 20,
    int? status,
  });

  Future<KbDocument> getDocument(String docId);

  Future<void> deleteDocument(String docId);

  Future<KbDocument> retryDocument(String docId);

  Future<KbDocument> reindexDocument(String docId);

  Future<KbDocument> submitQa(
    String kbId, {
    required String question,
    required String answer,
  });

  Future<KbDocument> submitNote(
    String kbId, {
    required String content,
    String? title,
  });

  Future<KbDocument> submitUrl(String kbId, {required String url});

  Future<KbDocument> submitFile(
    String kbId, {
    required String fileName,
    required Uint8List bytes,
    void Function(int sent, int total)? onProgress,
  });
}

class HttpKbRepository implements KbRepository {
  HttpKbRepository(this._api, {AetherUploadClient? uploader})
      : _uploader = uploader ?? AetherUploadClient(api: _api);

  final ApiClient _api;
  final AetherUploadClient _uploader;

  @override
  Future<List<ModelInfo>> fetchModels(String orgId) async {
    final data = await _api.get(
      '/api/v1/app/models',
      queryParameters: {'org_id': orgId},
    );
    return [for (final item in _mapList(data)) ModelInfo.fromJson(item)];
  }

  @override
  Future<List<KbInfo>> listKbs(String orgId) async {
    final data = await _api.get(
      '/api/v1/app/kbs',
      queryParameters: {'org_id': orgId},
    );
    return [for (final item in _mapList(data)) KbInfo.fromJson(item)];
  }

  @override
  Future<KbInfo> createKb({
    required String orgId,
    required String name,
    String? description,
    required String embeddingModelId,
  }) async {
    final trimmedDesc = description?.trim() ?? '';
    final data = await _api.post(
      '/api/v1/app/kbs',
      data: {
        'org_id': orgId,
        'name': name.trim(),
        if (trimmedDesc.isNotEmpty) 'description': trimmedDesc,
        'embedding_model_id': embeddingModelId,
      },
    );
    return KbInfo.fromJson(_map(data));
  }

  @override
  Future<KbInfo> getKb(String kbId) async {
    final data = await _api.get('/api/v1/app/kbs/$kbId');
    return KbInfo.fromJson(_map(data));
  }

  @override
  Future<KbInfo> updateKb(String kbId, {String? name, String? description}) async {
    final data = await _api.put(
      '/api/v1/app/kbs/$kbId',
      data: {
        if (name != null) 'name': name.trim(),
        if (description != null) 'description': description.trim(),
      },
    );
    return KbInfo.fromJson(_map(data));
  }

  @override
  Future<void> deleteKb(String kbId, {required String confirmName}) async {
    await _api.delete(
      '/api/v1/app/kbs/$kbId',
      data: {'confirm_name': confirmName},
    );
  }

  @override
  Future<int> reindexKb(String kbId) async {
    final data = await _api.post('/api/v1/app/kbs/$kbId/reindex');
    final queued = _map(data)['queued'];
    return queued is num ? queued.toInt() : 0;
  }

  @override
  Future<KbDocumentPage> listDocuments(
    String kbId, {
    int page = 1,
    int size = 20,
    int? status,
  }) async {
    final data = await _api.get(
      '/api/v1/app/kbs/$kbId/documents',
      queryParameters: {
        'page': page,
        'size': size,
        'status': ?status,
      },
    );
    return KbDocumentPage.fromJson(_map(data));
  }

  @override
  Future<KbDocument> getDocument(String docId) async {
    final data = await _api.get('/api/v1/app/documents/$docId');
    return KbDocument.fromJson(_map(data));
  }

  @override
  Future<void> deleteDocument(String docId) async {
    await _api.delete('/api/v1/app/documents/$docId');
  }

  @override
  Future<KbDocument> retryDocument(String docId) async {
    final data = await _api.post('/api/v1/app/documents/$docId/retry');
    return KbDocument.fromJson(_map(data));
  }

  @override
  Future<KbDocument> reindexDocument(String docId) async {
    final data = await _api.post('/api/v1/app/documents/$docId/reindex');
    return KbDocument.fromJson(_map(data));
  }

  Future<KbDocument> _submit(String kbId, Map<String, Object?> body) async {
    final data = await _api.post('/api/v1/app/kbs/$kbId/documents', data: body);
    return KbDocument.fromJson(_map(data));
  }

  @override
  Future<KbDocument> submitQa(
    String kbId, {
    required String question,
    required String answer,
  }) =>
      _submit(kbId, {
        'source_type': 'qa',
        'question': question.trim(),
        'answer': answer.trim(),
      });

  @override
  Future<KbDocument> submitNote(
    String kbId, {
    required String content,
    String? title,
  }) {
    final trimmedTitle = title?.trim() ?? '';
    return _submit(kbId, {
      'source_type': 'note',
      if (trimmedTitle.isNotEmpty) 'title': trimmedTitle,
      'content': content.trim(),
    });
  }

  @override
  Future<KbDocument> submitUrl(String kbId, {required String url}) =>
      _submit(kbId, {'source_type': 'url', 'url': url.trim()});

  @override
  Future<KbDocument> submitFile(
    String kbId, {
    required String fileName,
    required Uint8List bytes,
    void Function(int sent, int total)? onProgress,
  }) async {
    validateUploadFile(fileName, bytes);
    final upload = await _uploader.upload(
      fileName: fileName,
      bytes: bytes,
      kbId: kbId,
      onProgress: onProgress,
    );
    return _submit(kbId, {
      'source_type': 'file',
      'upload': {
        'resource_key': upload.resourceKey,
        'filename': upload.filename,
        'mime': upload.mime,
        'size': upload.size,
      },
    });
  }
}

final kbRepositoryProvider = Provider<KbRepository>(
  (ref) => HttpKbRepository(ref.watch(apiClientProvider)),
);

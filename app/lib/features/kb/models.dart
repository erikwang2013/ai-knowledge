int _asInt(Object? value) {
  if (value is num) return value.toInt();
  if (value is bool) return value ? 1 : 0;
  if (value is String) return int.tryParse(value.trim()) ?? 0;
  return 0;
}

String _asString(Object? value) => value?.toString() ?? '';

class ModelInfo {
  const ModelInfo({
    required this.id,
    required this.modelName,
    required this.kind,
    this.dimension = 0,
    this.isDefault = false,
  });

  factory ModelInfo.fromJson(Map<String, dynamic> json) => ModelInfo(
        id: _asString(json['id']),
        modelName: _asString(json['model_name']),
        kind: _asString(json['kind']),
        dimension: _asInt(json['dimension']),
        isDefault: json['is_default'] == true || _asInt(json['is_default']) == 1,
      );

  final String id;
  final String modelName;
  final String kind;
  final int dimension;
  final bool isDefault;

  bool get isEmbedding => kind == 'embedding';
}

class KbInfo {
  const KbInfo({
    required this.id,
    required this.orgId,
    required this.name,
    required this.embeddingModelId,
    this.description = '',
    this.status = 1,
  });

  factory KbInfo.fromJson(Map<String, dynamic> json) => KbInfo(
        id: _asString(json['id']),
        orgId: _asString(json['org_id']),
        name: _asString(json['name']),
        description: _asString(json['description']),
        embeddingModelId: _asString(json['embedding_model_id']),
        status: _asInt(json['status']),
      );

  final String id;
  final String orgId;
  final String name;
  final String description;
  final String embeddingModelId;
  final int status;
}

String docStatusLabel(int status) => switch (status) {
      0 => '待处理',
      1 => '解析中',
      2 => '索引中',
      3 => '就绪',
      4 => '失败',
      _ => '未知',
    };

class KbDocument {
  const KbDocument({
    required this.id,
    required this.kbId,
    required this.title,
    required this.sourceType,
    required this.status,
    this.error = '',
    this.chunkCount = 0,
    this.tokenCount = 0,
    this.version = 1,
    this.size = 0,
    this.mime = '',
    this.sourceUri = '',
  });

  factory KbDocument.fromJson(Map<String, dynamic> json) => KbDocument(
        id: _asString(json['id']),
        kbId: _asString(json['kb_id']),
        title: _asString(json['title']),
        sourceType: _asString(json['source_type']),
        status: _asInt(json['status']),
        error: _asString(json['error']),
        chunkCount: _asInt(json['chunk_count']),
        tokenCount: _asInt(json['token_count']),
        version: _asInt(json['version']),
        size: _asInt(json['size']),
        mime: _asString(json['mime']),
        sourceUri: _asString(json['source_uri']),
      );

  final String id;
  final String kbId;
  final String title;
  final String sourceType;
  final int status;
  final String error;
  final int chunkCount;
  final int tokenCount;
  final int version;
  final int size;
  final String mime;
  final String sourceUri;

  bool get isFailed => status == 4;
  String get statusLabel => docStatusLabel(status);
}

class KbDocumentPage {
  const KbDocumentPage({required this.list, required this.total});

  factory KbDocumentPage.fromJson(Map<String, dynamic> json) {
    final rawList = json['list'];
    final list = <KbDocument>[
      if (rawList is List)
        for (final item in rawList)
          if (item is Map) KbDocument.fromJson(Map<String, dynamic>.from(item)),
    ];
    return KbDocumentPage(
      list: list,
      total: json.containsKey('total') ? _asInt(json['total']) : list.length,
    );
  }

  final List<KbDocument> list;
  final int total;
}

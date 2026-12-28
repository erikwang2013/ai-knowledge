import 'dart:async';
import 'dart:typed_data';

import 'package:ai_knowledge/core/api_client.dart';
import 'package:ai_knowledge/features/kb/kb_repository.dart';
import 'package:ai_knowledge/features/kb/models.dart';

class FakeKbRepository implements KbRepository {
  List<ModelInfo> models = [];
  List<KbInfo> kbs = [];
  List<KbDocument> documents = [];
  List<ChunkInfo> chunks = [];
  RetrievalTestResult? retrieveResponse;

  Object? fetchModelsError;
  Object? listKbsError;
  Object? createKbError;
  Object? getKbError;
  Object? listDocsError;
  Object? deleteKbError;
  Object? deleteDocError;
  Object? retryDocError;
  Object? reindexDocError;
  Object? submitError;
  Object? listChunksError;
  Object? createChunkError;
  Object? updateChunkError;
  Object? setChunkEnabledError;
  Object? deleteChunkError;
  Object? retrieveError;

  Completer<void>? pendingCreate;
  Completer<void>? pendingSubmit;
  Completer<void>? pendingChunkCreate;
  Completer<void>? pendingChunkUpdate;
  Completer<void>? pendingRetrieve;

  int fetchModelsCalls = 0;
  int listKbsCalls = 0;
  int createKbCalls = 0;
  int listDocsCalls = 0;
  int deleteKbCalls = 0;
  int deleteDocCalls = 0;
  int retryDocCalls = 0;
  int reindexDocCalls = 0;
  int reindexKbCalls = 0;
  int submitQaCalls = 0;
  int submitNoteCalls = 0;
  int submitUrlCalls = 0;
  int submitFileCalls = 0;
  int listChunksCalls = 0;
  int createChunkCalls = 0;
  int updateChunkCalls = 0;
  int setChunkEnabledCalls = 0;
  int deleteChunkCalls = 0;
  int retrieveCalls = 0;

  int get submitCalls =>
      submitQaCalls + submitNoteCalls + submitUrlCalls + submitFileCalls;

  String? lastOrgId;
  String? lastCreateName;
  String? lastCreateDescription;
  String? lastCreateModelId;
  String? lastKbId;
  String? lastConfirmName;
  String? lastDocId;
  String? lastQuestion;
  String? lastAnswer;
  String? lastNoteContent;
  String? lastNoteTitle;
  String? lastUrl;
  String? lastFileName;
  Uint8List? lastFileBytes;
  void Function(int sent, int total)? lastOnProgress;
  String? lastChunkDocId;
  int? lastChunkPage;
  int? lastChunkSize;
  int? lastDocPage;
  int? lastDocSize;
  String? lastChunkId;
  String? lastChunkContent;
  String? lastExpectedHash;
  String? lastCreateHeading;
  bool? lastChunkEnabled;
  String? lastRetrieveKbId;
  String? lastQuery;
  int? lastTopK;

  void _throwIf(Object? error) {
    if (error != null) throw error;
  }

  String _hashOf(String content) => 'h-${content.hashCode.abs()}';

  @override
  Future<List<ModelInfo>> fetchModels(String orgId) async {
    fetchModelsCalls++;
    lastOrgId = orgId;
    _throwIf(fetchModelsError);
    return models;
  }

  @override
  Future<List<KbInfo>> listKbs(String orgId) async {
    listKbsCalls++;
    lastOrgId = orgId;
    _throwIf(listKbsError);
    return List.of(kbs);
  }

  @override
  Future<KbInfo> createKb({
    required String orgId,
    required String name,
    String? description,
    required String embeddingModelId,
  }) async {
    createKbCalls++;
    lastOrgId = orgId;
    lastCreateName = name;
    lastCreateDescription = description;
    lastCreateModelId = embeddingModelId;
    final pending = pendingCreate;
    if (pending != null) await pending.future;
    _throwIf(createKbError);
    final kb = KbInfo(
      id: 'kb-new-${kbs.length + 1}',
      orgId: orgId,
      name: name,
      description: description ?? '',
      embeddingModelId: embeddingModelId,
    );
    kbs.add(kb);
    return kb;
  }

  @override
  Future<KbInfo> getKb(String kbId) async {
    lastKbId = kbId;
    _throwIf(getKbError);
    final kb = kbs.where((k) => k.id == kbId).firstOrNull;
    if (kb == null) throw const ApiException(404, 'kb.not_found', '知识库不存在');
    return kb;
  }

  @override
  Future<KbInfo> updateKb(String kbId, {String? name, String? description}) async {
    final kb = await getKb(kbId);
    final updated = KbInfo(
      id: kb.id,
      orgId: kb.orgId,
      name: name ?? kb.name,
      description: description ?? kb.description,
      embeddingModelId: kb.embeddingModelId,
      status: kb.status,
    );
    kbs = [for (final k in kbs) if (k.id == kbId) updated else k];
    return updated;
  }

  @override
  Future<void> deleteKb(String kbId, {required String confirmName}) async {
    deleteKbCalls++;
    lastKbId = kbId;
    lastConfirmName = confirmName;
    _throwIf(deleteKbError);
    kbs.removeWhere((k) => k.id == kbId);
  }

  @override
  Future<int> reindexKb(String kbId) async {
    reindexKbCalls++;
    lastKbId = kbId;
    return 0;
  }

  @override
  Future<KbDocumentPage> listDocuments(
    String kbId, {
    int page = 1,
    int size = 20,
    int? status,
  }) async {
    listDocsCalls++;
    lastKbId = kbId;
    lastDocPage = page;
    lastDocSize = size;
    _throwIf(listDocsError);
    final list = status == null
        ? List.of(documents)
        : documents.where((d) => d.status == status).toList();
    final start = ((page - 1) * size).clamp(0, list.length).toInt();
    final end = start + size > list.length ? list.length : start + size;
    return KbDocumentPage(list: list.sublist(start, end), total: list.length);
  }

  @override
  Future<KbDocument> getDocument(String docId) async {
    lastDocId = docId;
    final doc = documents.where((d) => d.id == docId).firstOrNull;
    if (doc == null) throw const ApiException(404, 'doc.not_found', '文档不存在');
    return doc;
  }

  @override
  Future<void> deleteDocument(String docId) async {
    deleteDocCalls++;
    lastDocId = docId;
    _throwIf(deleteDocError);
    documents.removeWhere((d) => d.id == docId);
  }

  @override
  Future<KbDocument> retryDocument(String docId) async {
    retryDocCalls++;
    lastDocId = docId;
    final pending = pendingSubmit;
    if (pending != null) await pending.future;
    _throwIf(retryDocError);
    return _resetDoc(docId);
  }

  @override
  Future<KbDocument> reindexDocument(String docId) async {
    reindexDocCalls++;
    lastDocId = docId;
    final pending = pendingSubmit;
    if (pending != null) await pending.future;
    _throwIf(reindexDocError);
    return _resetDoc(docId);
  }

  @override
  Future<KbDocument> submitQa(
    String kbId, {
    required String question,
    required String answer,
  }) async {
    submitQaCalls++;
    lastKbId = kbId;
    lastQuestion = question;
    lastAnswer = answer;
    final pending = pendingSubmit;
    if (pending != null) await pending.future;
    _throwIf(submitError);
    return _addDoc(kbId, question, 'qa');
  }

  @override
  Future<KbDocument> submitNote(
    String kbId, {
    required String content,
    String? title,
  }) async {
    submitNoteCalls++;
    lastKbId = kbId;
    lastNoteContent = content;
    lastNoteTitle = title;
    final pending = pendingSubmit;
    if (pending != null) await pending.future;
    _throwIf(submitError);
    return _addDoc(kbId, (title == null || title.isEmpty) ? '未命名笔记' : title, 'note');
  }

  @override
  Future<KbDocument> submitUrl(String kbId, {required String url}) async {
    submitUrlCalls++;
    lastKbId = kbId;
    lastUrl = url;
    final pending = pendingSubmit;
    if (pending != null) await pending.future;
    _throwIf(submitError);
    return _addDoc(kbId, url, 'url');
  }

  @override
  Future<KbDocument> submitFile(
    String kbId, {
    required String fileName,
    required Uint8List bytes,
    void Function(int sent, int total)? onProgress,
  }) async {
    submitFileCalls++;
    lastKbId = kbId;
    lastFileName = fileName;
    lastFileBytes = bytes;
    lastOnProgress = onProgress;
    onProgress?.call(bytes.length ~/ 2, bytes.length);
    final pending = pendingSubmit;
    if (pending != null) await pending.future;
    _throwIf(submitError);
    onProgress?.call(bytes.length, bytes.length);
    return _addDoc(kbId, fileName, 'file');
  }

  @override
  Future<ChunkPage> listChunks(String docId, {int page = 1, int size = 50}) async {
    listChunksCalls++;
    lastChunkDocId = docId;
    lastChunkPage = page;
    lastChunkSize = size;
    _throwIf(listChunksError);
    final sorted = List.of(chunks)..sort((a, b) => a.ordinal.compareTo(b.ordinal));
    final start = ((page - 1) * size).clamp(0, sorted.length).toInt();
    final end = start + size > sorted.length ? sorted.length : start + size;
    return ChunkPage(list: sorted.sublist(start, end), total: chunks.length);
  }

  @override
  Future<ChunkInfo> createChunk(
    String docId, {
    required String content,
    String? headingPath,
  }) async {
    createChunkCalls++;
    lastChunkDocId = docId;
    lastChunkContent = content;
    lastCreateHeading = headingPath;
    final pending = pendingChunkCreate;
    if (pending != null) await pending.future;
    _throwIf(createChunkError);
    final maxOrdinal = chunks.isEmpty
        ? -1
        : chunks.map((c) => c.ordinal).reduce((a, b) => a > b ? a : b);
    final created = ChunkInfo(
      id: 'c-new-${chunks.length + 1}',
      ordinal: maxOrdinal + 1,
      content: content,
      headingPath: headingPath ?? '',
      tokenCount: content.length,
      enabled: true,
      contentHash: _hashOf(content),
    );
    chunks.add(created);
    return created;
  }

  @override
  Future<ChunkInfo> updateChunk(
    String chunkId, {
    required String content,
    required String expectedContentHash,
  }) async {
    updateChunkCalls++;
    lastChunkId = chunkId;
    lastChunkContent = content;
    lastExpectedHash = expectedContentHash;
    final pending = pendingChunkUpdate;
    if (pending != null) await pending.future;
    _throwIf(updateChunkError);
    final idx = chunks.indexWhere((c) => c.id == chunkId);
    if (idx < 0) throw const ApiException(404, 'chunk.not_found', '分块不存在');
    final chunk = chunks[idx];
    if (chunk.contentHash != expectedContentHash) {
      throw const ApiException(409, 'chunk.version_conflict', '分块内容已被修改，请刷新后重试');
    }
    final updated = chunk.copyWith(
      content: content,
      contentHash: _hashOf(content),
      tokenCount: content.length,
    );
    chunks[idx] = updated;
    return updated;
  }

  @override
  Future<ChunkInfo> setChunkEnabled(String chunkId, {required bool enabled}) async {
    setChunkEnabledCalls++;
    lastChunkId = chunkId;
    lastChunkEnabled = enabled;
    _throwIf(setChunkEnabledError);
    final idx = chunks.indexWhere((c) => c.id == chunkId);
    if (idx < 0) throw const ApiException(404, 'chunk.not_found', '分块不存在');
    final updated = chunks[idx].copyWith(enabled: enabled);
    chunks[idx] = updated;
    return updated;
  }

  @override
  Future<void> deleteChunk(String chunkId) async {
    deleteChunkCalls++;
    lastChunkId = chunkId;
    _throwIf(deleteChunkError);
    chunks.removeWhere((c) => c.id == chunkId);
  }

  @override
  Future<RetrievalTestResult> retrieveTest(
    String kbId, {
    required String query,
    int? topK,
  }) async {
    retrieveCalls++;
    lastRetrieveKbId = kbId;
    lastQuery = query;
    lastTopK = topK;
    final pending = pendingRetrieve;
    if (pending != null) await pending.future;
    _throwIf(retrieveError);
    return retrieveResponse ??
        const RetrievalTestResult(results: [], timings: RetrievalTimings());
  }

  KbDocument _resetDoc(String docId) {
    final idx = documents.indexWhere((d) => d.id == docId);
    if (idx < 0) throw const ApiException(404, 'doc.not_found', '文档不存在');
    final d = documents[idx];
    final updated = KbDocument(
      id: d.id,
      kbId: d.kbId,
      title: d.title,
      sourceType: d.sourceType,
      status: 0,
      error: '',
      chunkCount: d.chunkCount,
      tokenCount: d.tokenCount,
      version: d.version,
      size: d.size,
      mime: d.mime,
    );
    documents[idx] = updated;
    return updated;
  }

  KbDocument _addDoc(String kbId, String title, String sourceType) {
    final doc = KbDocument(
      id: 'doc-new-${documents.length + 1}',
      kbId: kbId,
      title: title,
      sourceType: sourceType,
      status: 0,
    );
    documents.insert(0, doc);
    return doc;
  }
}

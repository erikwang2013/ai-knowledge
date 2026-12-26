import 'dart:async';
import 'dart:typed_data';

import 'package:ai_knowledge/core/api_client.dart';
import 'package:ai_knowledge/core/session.dart';
import 'package:ai_knowledge/features/auth/auth_repository.dart';
import 'package:ai_knowledge/features/home/home_page.dart';
import 'package:ai_knowledge/features/kb/file_picker_service.dart';
import 'package:ai_knowledge/features/kb/kb_create_page.dart';
import 'package:ai_knowledge/features/kb/kb_detail_page.dart';
import 'package:ai_knowledge/features/kb/kb_list_page.dart';
import 'package:ai_knowledge/features/kb/kb_repository.dart';
import 'package:ai_knowledge/features/kb/models.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:go_router/go_router.dart';

class MemoryTokenStore implements TokenStore {
  String? value;

  @override
  Future<String?> read() async => value;

  @override
  Future<void> write(String token) async {
    value = token;
  }

  @override
  Future<void> delete() async {
    value = null;
  }
}

class FakeAuthRepository implements AuthRepository {
  MeData meData = const MeData(
    user: AppUser(id: 'u1', username: 'alice', nickname: 'alice'),
    orgs: [
      OrgInfo(id: 'org1', name: '个人空间', kind: 0, role: 'owner'),
    ],
    defaultOrgId: 'org1',
  );

  @override
  Future<MeData> fetchMe() async => meData;

  @override
  Future<CaptchaInfo> fetchCaptcha() async => const CaptchaInfo.disabled();

  @override
  Future<void> login({
    required String username,
    required String password,
    required String captchaId,
    required Object? captcha,
  }) async {}

  @override
  Future<void> register({
    required String username,
    required String password,
    required String captchaId,
    required Object? captcha,
  }) async {}

  @override
  Future<void> logout() async {}
}

class FakeFilePicker implements FilePickerService {
  PickedFile? next;
  Object? error;
  int calls = 0;

  @override
  Future<PickedFile?> pickFile() async {
    calls++;
    if (error != null) throw error!;
    return next;
  }
}

const chatModel = ModelInfo(id: 'm-chat', modelName: 'gpt-4o', kind: 'chat');
const embModel = ModelInfo(
  id: 'm-emb',
  modelName: 'text-embedding-3',
  kind: 'embedding',
  dimension: 1536,
  isDefault: true,
);
const embModel2 = ModelInfo(
  id: 'm-emb-2',
  modelName: 'bge-m3',
  kind: 'embedding',
  dimension: 1024,
);

KbInfo sampleKb({String id = 'kb1', String name = '产品知识库'}) => KbInfo(
      id: id,
      orgId: 'org1',
      name: name,
      description: '产品文档与 FAQ',
      embeddingModelId: 'm-emb',
    );

KbDocument sampleDoc({
  String id = 'd1',
  String title = '产品手册.pdf',
  int status = 3,
  String error = '',
  int chunkCount = 5,
  String sourceType = 'file',
}) =>
    KbDocument(
      id: id,
      kbId: 'kb1',
      title: title,
      sourceType: sourceType,
      status: status,
      error: error,
      chunkCount: chunkCount,
    );

class FakeKbRepository implements KbRepository {
  List<ModelInfo> models = [];
  List<KbInfo> kbs = [];
  List<KbDocument> documents = [];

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

  Completer<void>? pendingCreate;
  Completer<void>? pendingSubmit;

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

  void _throwIf(Object? error) {
    if (error != null) throw error;
  }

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
    _throwIf(listDocsError);
    final list = status == null
        ? List.of(documents)
        : documents.where((d) => d.status == status).toList();
    return KbDocumentPage(list: list, total: list.length);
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

Future<Session> newTestSession() async {
  final session = Session(store: MemoryTokenStore());
  await session.setToken('tok');
  return session;
}

Widget buildKbApp({
  required Session session,
  required FakeAuthRepository auth,
  required FakeKbRepository kb,
  FakeFilePicker? picker,
  String initialLocation = '/kbs',
}) {
  final router = GoRouter(
    initialLocation: initialLocation,
    routes: [
      GoRoute(path: '/', builder: (context, state) => const HomePage()),
      GoRoute(path: '/kbs', builder: (context, state) => const KbListPage()),
      GoRoute(
        path: '/kbs/create',
        builder: (context, state) => const KbCreatePage(),
      ),
      GoRoute(
        path: '/kbs/:id',
        builder: (context, state) =>
            KbDetailPage(kbId: state.pathParameters['id']!),
      ),
    ],
  );
  return ProviderScope(
    overrides: [
      sessionProvider.overrideWithValue(session),
      authRepositoryProvider.overrideWithValue(auth),
      kbRepositoryProvider.overrideWithValue(kb),
      if (picker != null) filePickerServiceProvider.overrideWithValue(picker),
    ],
    child: MaterialApp.router(routerConfig: router),
  );
}

Future<void> unmount(WidgetTester tester) async {
  await tester.pumpWidget(const SizedBox.shrink());
  await tester.pump();
}

Future<({FakeKbRepository kb, FakeAuthRepository auth, Session session, FakeFilePicker picker})>
    pumpKbApp(
  WidgetTester tester, {
  FakeKbRepository? kb,
  String location = '/kbs',
}) async {
  tester.view.physicalSize = const Size(1000, 1600);
  tester.view.devicePixelRatio = 1.0;
  addTearDown(tester.view.reset);
  final session = await newTestSession();
  final auth = FakeAuthRepository();
  final repo = kb ?? FakeKbRepository();
  final picker = FakeFilePicker();
  await tester.pumpWidget(
    buildKbApp(
      session: session,
      auth: auth,
      kb: repo,
      picker: picker,
      initialLocation: location,
    ),
  );
  await tester.pumpAndSettle();
  return (kb: repo, auth: auth, session: session, picker: picker);
}

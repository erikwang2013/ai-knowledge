import 'package:ai_knowledge/core/session.dart';
import 'package:ai_knowledge/features/auth/auth_repository.dart';
import 'package:ai_knowledge/features/home/home_page.dart';
import 'package:ai_knowledge/features/kb/doc_detail_page.dart';
import 'package:ai_knowledge/features/kb/file_picker_service.dart';
import 'package:ai_knowledge/features/kb/kb_create_page.dart';
import 'package:ai_knowledge/features/kb/kb_detail_page.dart';
import 'package:ai_knowledge/features/kb/kb_list_page.dart';
import 'package:ai_knowledge/features/kb/kb_repository.dart';
import 'package:ai_knowledge/features/kb/models.dart';
import 'package:ai_knowledge/features/kb/retrieval_test_page.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:go_router/go_router.dart';

import 'kb_fake_repository.dart';

export 'kb_fake_repository.dart';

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

ChunkInfo sampleChunk({
  String id = 'c1',
  int ordinal = 0,
  String content = '分块内容',
  String headingPath = '第一章 / 概述',
  int tokenCount = 12,
  bool enabled = true,
  String? contentHash,
}) =>
    ChunkInfo(
      id: id,
      ordinal: ordinal,
      content: content,
      headingPath: headingPath,
      tokenCount: tokenCount,
      enabled: enabled,
      contentHash: contentHash ?? 'h-$id',
    );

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
      GoRoute(
        path: '/kbs/:id/docs/:docId',
        builder: (context, state) => DocDetailPage(
          kbId: state.pathParameters['id']!,
          docId: state.pathParameters['docId']!,
        ),
      ),
      GoRoute(
        path: '/kbs/:id/retrieval-test',
        builder: (context, state) =>
            RetrievalTestPage(kbId: state.pathParameters['id']!),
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

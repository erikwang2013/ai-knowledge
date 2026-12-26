import 'dart:async';

import 'package:ai_knowledge/core/api_client.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'kb_test_helpers.dart';

void main() {
  group('首页入口', () {
    testWidgets('home entry navigates to KB list', (tester) async {
      final kb = FakeKbRepository()..kbs = [sampleKb()];
      await pumpKbApp(tester, kb: kb, location: '/');

      expect(find.byKey(const Key('home_kb_entry')), findsOneWidget);
      await tester.tap(find.byKey(const Key('home_kb_entry')));
      await tester.pumpAndSettle();

      expect(kb.listKbsCalls, 1);
      expect(find.text('产品知识库'), findsOneWidget);
    });
  });

  group('知识库列表', () {
    testWidgets('renders KBs for selected org and navigates to create page',
        (tester) async {
      final kb = FakeKbRepository()
        ..models = [chatModel, embModel]
        ..kbs = [sampleKb(), sampleKb(id: 'kb2', name: '研发知识库')];
      final app = await pumpKbApp(tester, kb: kb);

      expect(app.kb.listKbsCalls, 1);
      expect(app.kb.lastOrgId, 'org1');
      expect(find.text('产品知识库'), findsOneWidget);
      expect(find.text('研发知识库'), findsOneWidget);
      expect(find.text('产品文档与 FAQ'), findsNWidgets(2));

      await tester.tap(find.byKey(const Key('kb_create_button')));
      await tester.pumpAndSettle();
      expect(find.byKey(const Key('kb_create_name')), findsOneWidget);
      expect(app.kb.fetchModelsCalls, 1);

      await tester.enterText(find.byKey(const Key('kb_create_name')), '客服知识库');
      await tester.tap(find.byKey(const Key('kb_create_submit')));
      await tester.pumpAndSettle();

      expect(app.kb.createKbCalls, 1);
      expect(app.kb.lastCreateName, '客服知识库');
      expect(app.kb.lastCreateModelId, 'm-emb');
      expect(find.byKey(const Key('kb_item_kb-new-3')), findsOneWidget);
      expect(find.text('客服知识库'), findsOneWidget);
      expect(app.kb.listKbsCalls, 2);
    });

    testWidgets('shows readable error when list request fails', (tester) async {
      final kb = FakeKbRepository()
        ..listKbsError =
            const ApiException(403, 'org.role_denied', '无权执行此操作');
      await pumpKbApp(tester, kb: kb);

      expect(find.text('只有组织管理员可以执行此操作'), findsOneWidget);

      kb.listKbsError = null;
      kb.kbs = [sampleKb()];
      await tester.tap(find.byKey(const Key('kb_list_retry')));
      await tester.pumpAndSettle();
      expect(find.text('产品知识库'), findsOneWidget);
    });

    testWidgets('delete KB shows confirm, cancel is no-op, confirm calls API with name',
        (tester) async {
      final kb = FakeKbRepository()..kbs = [sampleKb()];
      await pumpKbApp(tester, kb: kb);

      await tester.tap(find.byKey(const Key('kb_delete_kb1')));
      await tester.pumpAndSettle();
      expect(find.text('删除知识库'), findsOneWidget);
      expect(find.textContaining('产品知识库'), findsWidgets);

      await tester.tap(find.byKey(const Key('kb_delete_cancel')));
      await tester.pumpAndSettle();
      expect(kb.deleteKbCalls, 0);
      expect(find.byKey(const Key('kb_item_kb1')), findsOneWidget);

      await tester.tap(find.byKey(const Key('kb_delete_kb1')));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const Key('kb_delete_confirm')));
      await tester.pumpAndSettle();
      expect(kb.deleteKbCalls, 1);
      expect(kb.lastKbId, 'kb1');
      expect(kb.lastConfirmName, '产品知识库');
      expect(find.byKey(const Key('kb_item_kb1')), findsNothing);
    });

    testWidgets('delete KB permission error is shown readably', (tester) async {
      final kb = FakeKbRepository()
        ..kbs = [sampleKb()]
        ..deleteKbError =
            const ApiException(403, 'org.role_denied', '无权执行此操作');
      await pumpKbApp(tester, kb: kb);

      await tester.tap(find.byKey(const Key('kb_delete_kb1')));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const Key('kb_delete_confirm')));
      await tester.pumpAndSettle();

      expect(kb.deleteKbCalls, 1);
      expect(find.text('只有组织管理员可以执行此操作'), findsOneWidget);
      expect(find.byKey(const Key('kb_item_kb1')), findsOneWidget);
    });
  });

  group('创建知识库', () {
    testWidgets('validates name and filters embedding models', (tester) async {
      final kb = FakeKbRepository()..models = [chatModel, embModel, embModel2];
      final app = await pumpKbApp(tester, kb: kb, location: '/kbs/create');

      expect(app.kb.fetchModelsCalls, 1);
      expect(app.kb.lastOrgId, 'org1');

      await tester.tap(find.byKey(const Key('kb_create_submit')));
      await tester.pumpAndSettle();
      expect(find.text('请输入知识库名称'), findsOneWidget);
      expect(kb.createKbCalls, 0);

      await tester.enterText(find.byKey(const Key('kb_create_name')), 'a' * 65);
      await tester.tap(find.byKey(const Key('kb_create_submit')));
      await tester.pumpAndSettle();
      expect(find.text('知识库名称不能超过 64 个字符'), findsOneWidget);
      expect(kb.createKbCalls, 0);

      await tester.tap(find.byKey(const Key('kb_create_model')));
      await tester.pumpAndSettle();
      expect(find.text('gpt-4o'), findsNothing);
      expect(find.text('bge-m3'), findsOneWidget);
      await tester.tap(find.text('bge-m3').last);
      await tester.pumpAndSettle();

      await tester.enterText(find.byKey(const Key('kb_create_name')), '  客服知识库  ');
      await tester.enterText(find.byKey(const Key('kb_create_desc')), '  FAQ 与工单  ');
      await tester.tap(find.byKey(const Key('kb_create_submit')));
      await tester.pumpAndSettle();

      expect(kb.createKbCalls, 1);
      expect(kb.lastOrgId, 'org1');
      expect(kb.lastCreateName, '客服知识库');
      expect(kb.lastCreateDescription, 'FAQ 与工单');
      expect(kb.lastCreateModelId, 'm-emb-2');
      expect(find.byKey(const Key('kb_item_kb-new-1')), findsOneWidget);
    });

    testWidgets('failure keeps form and shows readable error; double tap submits once',
        (tester) async {
      final kb = FakeKbRepository()
        ..models = [embModel]
        ..createKbError =
            const ApiException(400, 'kb.embedding_model_invalid', '嵌入模型不存在或不可用');
      final app = await pumpKbApp(tester, kb: kb, location: '/kbs/create');

      await tester.enterText(find.byKey(const Key('kb_create_name')), '我的知识库');
      await tester.tap(find.byKey(const Key('kb_create_submit')));
      await tester.pumpAndSettle();

      expect(kb.createKbCalls, 1);
      expect(find.text('嵌入模型不存在或不可用'), findsOneWidget);
      expect(find.text('我的知识库'), findsOneWidget);

      kb.createKbError = null;
      kb.pendingCreate = Completer<void>();
      await tester.tap(find.byKey(const Key('kb_create_submit')));
      await tester.tap(find.byKey(const Key('kb_create_submit')));
      await tester.pump();
      expect(kb.createKbCalls, 2);
      expect(
        tester
            .widget<FilledButton>(find.byKey(const Key('kb_create_submit')))
            .onPressed,
        isNull,
      );
      kb.pendingCreate!.complete();
      await tester.pumpAndSettle();
      expect(app.kb.createKbCalls, 2);
      expect(find.text('我的知识库'), findsOneWidget);
    });

    testWidgets('blocks submit when no embedding model is available',
        (tester) async {
      final kb = FakeKbRepository()..models = [chatModel];
      await pumpKbApp(tester, kb: kb, location: '/kbs/create');

      expect(find.text('暂无可用的嵌入模型'), findsOneWidget);
      await tester.enterText(find.byKey(const Key('kb_create_name')), '知识库');
      await tester.tap(find.byKey(const Key('kb_create_submit')));
      await tester.pumpAndSettle();
      expect(kb.createKbCalls, 0);
    });
  });
}

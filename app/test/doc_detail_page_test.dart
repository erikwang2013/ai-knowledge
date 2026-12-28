import 'dart:async';

import 'package:ai_knowledge/core/api_client.dart';
import 'package:ai_knowledge/features/kb/models.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'kb_test_helpers.dart';

FakeKbRepository _docRepo({
  KbDocument? doc,
  List<ChunkInfo> chunks = const [],
}) {
  return FakeKbRepository()
    ..kbs = [sampleKb()]
    ..documents = [
      doc ??
          sampleDoc(
            id: 'd1',
            title: '产品手册.pdf',
            status: 3,
            chunkCount: chunks.length,
          ),
    ]
    ..chunks = List.of(chunks);
}

Future<FakeKbRepository> _pumpDoc(WidgetTester tester, FakeKbRepository kb) async {
  final app = await pumpKbApp(tester, kb: kb, location: '/kbs/kb1/docs/d1');
  return app.kb;
}

void main() {
  group('文档详情与分块管理', () {
    testWidgets('renders document header and chunks ordered by ordinal', (tester) async {
      final kb = _docRepo(chunks: [
        sampleChunk(
          id: 'c2',
          ordinal: 1,
          content: '第二段：常见问题解答',
          headingPath: '第二章 / 常见问题',
          tokenCount: 34,
          enabled: false,
          contentHash: 'h-c2',
        ),
        sampleChunk(
          id: 'c1',
          ordinal: 0,
          content: '第一段：产品安装与配置说明',
          headingPath: '第一章 / 概述',
          tokenCount: 12,
          contentHash: 'h-c1',
        ),
      ]);
      await _pumpDoc(tester, kb);

      expect(find.text('产品手册.pdf'), findsOneWidget);
      expect(
        tester.widget<Text>(find.byKey(const Key('doc_detail_status'))).data,
        '就绪',
      );
      expect(find.text('分块（2）'), findsOneWidget);
      expect(find.byKey(const Key('chunk_add_button')), findsOneWidget);

      expect(find.textContaining('第一段：产品安装与配置说明'), findsOneWidget);
      expect(find.text('第一章 / 概述'), findsOneWidget);
      expect(find.text('12 tokens'), findsOneWidget);
      expect(find.textContaining('第二段：常见问题解答'), findsOneWidget);
      expect(find.text('第二章 / 常见问题'), findsOneWidget);
      expect(find.text('34 tokens'), findsOneWidget);

      expect(
        tester.widget<Switch>(find.byKey(const Key('chunk_toggle_c1'))).value,
        isTrue,
      );
      expect(
        tester.widget<Switch>(find.byKey(const Key('chunk_toggle_c2'))).value,
        isFalse,
      );
      expect(find.byKey(const Key('chunk_edit_c1')), findsOneWidget);
      expect(find.byKey(const Key('chunk_delete_c1')), findsOneWidget);

      final firstTop = tester.getTopLeft(find.byKey(const Key('chunk_item_c1'))).dy;
      final secondTop = tester.getTopLeft(find.byKey(const Key('chunk_item_c2'))).dy;
      expect(firstTop, lessThan(secondTop));
      await unmount(tester);
    });

    testWidgets('toggle switch calls setChunkEnabled and reverts on error', (tester) async {
      final kb = _docRepo(chunks: [
        sampleChunk(id: 'c1', content: '第一段内容', enabled: true, contentHash: 'h-c1'),
      ]);
      await _pumpDoc(tester, kb);

      await tester.tap(find.byKey(const Key('chunk_toggle_c1')));
      await tester.pumpAndSettle();
      expect(kb.setChunkEnabledCalls, 1);
      expect(kb.lastChunkId, 'c1');
      expect(kb.lastChunkEnabled, isFalse);
      expect(
        tester.widget<Switch>(find.byKey(const Key('chunk_toggle_c1'))).value,
        isFalse,
      );

      kb.setChunkEnabledError = const ApiException(
        500,
        'common.dependency_unavailable',
        '更新向量索引失败: connection refused',
      );
      await tester.tap(find.byKey(const Key('chunk_toggle_c1')));
      await tester.pumpAndSettle();
      expect(kb.setChunkEnabledCalls, 2);
      expect(kb.lastChunkEnabled, isTrue);
      expect(
        tester.widget<Switch>(find.byKey(const Key('chunk_toggle_c1'))).value,
        isFalse,
      );
      expect(find.text('更新向量索引失败: connection refused'), findsOneWidget);
      await unmount(tester);
    });

    testWidgets('delete chunk confirms with snippet and last-chunk warning; cancel is no-op',
        (tester) async {
      final kb = _docRepo(chunks: [
        sampleChunk(id: 'c1', ordinal: 0, content: '第一段需要删除的内容', contentHash: 'h-c1'),
        sampleChunk(id: 'c2', ordinal: 1, content: '第二段保留的内容', contentHash: 'h-c2'),
      ]);
      await _pumpDoc(tester, kb);

      await tester.tap(find.byKey(const Key('chunk_delete_c1')));
      await tester.pumpAndSettle();
      expect(find.text('删除分块'), findsOneWidget);
      final dialog = find.byType(AlertDialog);
      expect(
        find.descendant(of: dialog, matching: find.textContaining('第一段需要删除的内容')),
        findsOneWidget,
      );
      expect(
        find.descendant(of: dialog, matching: find.textContaining('检索与引用将不再包含该块')),
        findsOneWidget,
      );
      expect(find.textContaining('该文档将不再可被检索'), findsNothing);

      await tester.tap(find.byKey(const Key('chunk_delete_cancel')));
      await tester.pumpAndSettle();
      expect(kb.deleteChunkCalls, 0);
      expect(find.byKey(const Key('chunk_item_c1')), findsOneWidget);

      await tester.tap(find.byKey(const Key('chunk_delete_c1')));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const Key('chunk_delete_confirm')));
      await tester.pumpAndSettle();
      expect(kb.deleteChunkCalls, 1);
      expect(kb.lastChunkId, 'c1');
      expect(find.byKey(const Key('chunk_item_c1')), findsNothing);
      expect(find.text('分块（1）'), findsOneWidget);

      await tester.tap(find.byKey(const Key('chunk_delete_c2')));
      await tester.pumpAndSettle();
      expect(
        find.descendant(
          of: find.byType(AlertDialog),
          matching: find.textContaining('该文档将不再可被检索'),
        ),
        findsOneWidget,
      );
      await tester.tap(find.byKey(const Key('chunk_delete_confirm')));
      await tester.pumpAndSettle();
      expect(kb.deleteChunkCalls, 2);
      expect(find.byKey(const Key('chunk_item_c2')), findsNothing);
      expect(find.text('分块（0）'), findsOneWidget);
      expect(find.text('暂无分块'), findsOneWidget);
      await unmount(tester);
    });

    testWidgets('failed document retry/reindex confirm impact and disable buttons in flight',
        (tester) async {
      final kb = _docRepo(
        doc: sampleDoc(
          id: 'd1',
          title: '产品手册.pdf',
          status: 4,
          error: '解析失败：文件损坏',
          chunkCount: 1,
        ),
        chunks: [sampleChunk(id: 'c1', content: '已有分块', contentHash: 'h-c1')],
      );
      await _pumpDoc(tester, kb);

      expect(
        tester.widget<Text>(find.byKey(const Key('doc_detail_status'))).data,
        '失败',
      );
      expect(find.text('解析失败：文件损坏'), findsOneWidget);
      expect(find.byKey(const Key('doc_retry_button')), findsOneWidget);

      await tester.tap(find.byKey(const Key('doc_retry_button')));
      await tester.pumpAndSettle();
      expect(find.text('重试文档'), findsOneWidget);
      final retryDialog = find.byType(AlertDialog);
      expect(
        find.descendant(of: retryDialog, matching: find.textContaining('产品手册.pdf')),
        findsOneWidget,
      );
      expect(
        find.descendant(of: retryDialog, matching: find.textContaining('1 个分块')),
        findsOneWidget,
      );
      await tester.tap(find.byKey(const Key('doc_retry_cancel')));
      await tester.pumpAndSettle();
      expect(kb.retryDocCalls, 0);

      kb.pendingSubmit = Completer<void>();
      await tester.tap(find.byKey(const Key('doc_retry_button')));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const Key('doc_retry_confirm')));
      await tester.pumpAndSettle();
      expect(kb.retryDocCalls, 1);
      expect(
        tester.widget<TextButton>(find.byKey(const Key('doc_retry_button'))).onPressed,
        isNull,
      );
      expect(
        tester.widget<TextButton>(find.byKey(const Key('doc_reindex_button'))).onPressed,
        isNull,
      );

      kb.pendingSubmit!.complete();
      kb.pendingSubmit = null;
      await tester.pumpAndSettle();
      expect(
        tester.widget<Text>(find.byKey(const Key('doc_detail_status'))).data,
        '待处理',
      );
      expect(find.byKey(const Key('doc_retry_button')), findsNothing);

      await tester.tap(find.byKey(const Key('doc_reindex_button')));
      await tester.pumpAndSettle();
      expect(find.text('重建文档索引'), findsOneWidget);
      final reindexDialog = find.byType(AlertDialog);
      expect(
        find.descendant(of: reindexDialog, matching: find.textContaining('产品手册.pdf')),
        findsOneWidget,
      );
      expect(
        find.descendant(of: reindexDialog, matching: find.textContaining('1 个分块')),
        findsOneWidget,
      );
      await tester.tap(find.byKey(const Key('doc_reindex_cancel')));
      await tester.pumpAndSettle();
      expect(kb.reindexDocCalls, 0);

      await tester.tap(find.byKey(const Key('doc_reindex_button')));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const Key('doc_reindex_confirm')));
      await tester.pumpAndSettle();
      expect(kb.reindexDocCalls, 1);
      expect(kb.lastDocId, 'd1');
      await unmount(tester);
    });

    testWidgets('edit sheet disables save when unchanged or blank; save sends expected_content_hash',
        (tester) async {
      final kb = _docRepo(chunks: [
        sampleChunk(id: 'c1', content: '原始分块内容', contentHash: 'h-c1'),
      ]);
      await _pumpDoc(tester, kb);

      await tester.tap(find.byKey(const Key('chunk_edit_c1')));
      await tester.pumpAndSettle();
      final field = find.byKey(const Key('chunk_edit_content_field'));
      expect(tester.widget<TextField>(field).controller!.text, '原始分块内容');
      expect(
        tester.widget<FilledButton>(find.byKey(const Key('chunk_edit_save'))).onPressed,
        isNull,
      );

      await tester.enterText(field, '   ');
      await tester.pump();
      expect(
        tester.widget<FilledButton>(find.byKey(const Key('chunk_edit_save'))).onPressed,
        isNull,
      );

      await tester.enterText(field, '  修改后的内容  ');
      await tester.pump();
      expect(
        tester.widget<FilledButton>(find.byKey(const Key('chunk_edit_save'))).onPressed,
        isNotNull,
      );

      await tester.tap(find.byKey(const Key('chunk_edit_save')));
      await tester.pumpAndSettle();
      expect(kb.updateChunkCalls, 1);
      expect(kb.lastChunkId, 'c1');
      expect(kb.lastChunkContent, '修改后的内容');
      expect(kb.lastExpectedHash, 'h-c1');
      expect(find.byKey(const Key('chunk_edit_save')), findsNothing);
      expect(find.textContaining('修改后的内容'), findsOneWidget);
      expect(find.textContaining('原始分块内容'), findsNothing);
      await unmount(tester);
    });

    testWidgets('edit conflict shows message and reload refetches chunks', (tester) async {
      final kb = _docRepo(chunks: [
        sampleChunk(id: 'c1', content: '原始内容', contentHash: 'h-c1'),
      ]);
      await _pumpDoc(tester, kb);
      final listCallsBefore = kb.listChunksCalls;

      await tester.tap(find.byKey(const Key('chunk_edit_c1')));
      await tester.pumpAndSettle();
      await tester.enterText(
        find.byKey(const Key('chunk_edit_content_field')),
        '本地修改',
      );
      await tester.pump();
      kb.updateChunkError = const ApiException(
        409,
        'chunk.version_conflict',
        '分块内容已被修改，请刷新后重试',
      );
      await tester.tap(find.byKey(const Key('chunk_edit_save')));
      await tester.pumpAndSettle();

      expect(kb.updateChunkCalls, 1);
      expect(kb.lastExpectedHash, 'h-c1');
      expect(find.text('该分块已被他人修改'), findsOneWidget);
      expect(find.byKey(const Key('chunk_edit_reload')), findsOneWidget);
      expect(find.byKey(const Key('chunk_edit_content_field')), findsOneWidget);
      expect(
        tester.widget<FilledButton>(find.byKey(const Key('chunk_edit_save'))).onPressed,
        isNull,
      );

      kb.updateChunkError = null;
      kb.chunks = [
        sampleChunk(id: 'c1', content: '他人修改后的内容', contentHash: 'h-c99'),
      ];
      await tester.tap(find.byKey(const Key('chunk_edit_reload')));
      await tester.pumpAndSettle();
      expect(kb.listChunksCalls, listCallsBefore + 1);
      expect(find.byKey(const Key('chunk_edit_content_field')), findsNothing);
      expect(find.textContaining('他人修改后的内容'), findsOneWidget);
      expect(find.textContaining('原始内容'), findsNothing);
      await unmount(tester);
    });

    testWidgets('add chunk disables empty submit, calls createChunk and refreshes list',
        (tester) async {
      final kb = _docRepo(chunks: [
        sampleChunk(id: 'c1', content: '已有分块', contentHash: 'h-c1'),
      ]);
      await _pumpDoc(tester, kb);
      final listCallsBefore = kb.listChunksCalls;

      await tester.tap(find.byKey(const Key('chunk_add_button')));
      await tester.pumpAndSettle();
      expect(
        tester.widget<FilledButton>(find.byKey(const Key('chunk_add_confirm'))).onPressed,
        isNull,
      );

      await tester.enterText(find.byKey(const Key('chunk_add_content_field')), '   ');
      await tester.pump();
      expect(
        tester.widget<FilledButton>(find.byKey(const Key('chunk_add_confirm'))).onPressed,
        isNull,
      );

      await tester.enterText(find.byKey(const Key('chunk_add_content_field')), '新增的分块内容');
      await tester.enterText(find.byKey(const Key('chunk_add_heading_field')), '第二章 / 进阶');
      await tester.pump();
      expect(
        tester.widget<FilledButton>(find.byKey(const Key('chunk_add_confirm'))).onPressed,
        isNotNull,
      );

      kb.pendingChunkCreate = Completer<void>();
      await tester.tap(find.byKey(const Key('chunk_add_confirm')));
      await tester.pumpAndSettle();
      expect(kb.createChunkCalls, 1);
      expect(
        tester.widget<FilledButton>(find.byKey(const Key('chunk_add_confirm'))).onPressed,
        isNull,
      );
      await tester.tapAt(const Offset(5, 5));
      await tester.pump();
      expect(find.byKey(const Key('chunk_add_confirm')), findsOneWidget);
      await tester.binding.handlePopRoute();
      await tester.pump();
      expect(find.byKey(const Key('chunk_add_confirm')), findsOneWidget);

      kb.pendingChunkCreate!.complete();
      kb.pendingChunkCreate = null;
      await tester.pumpAndSettle();
      expect(kb.lastChunkDocId, 'd1');
      expect(kb.lastChunkContent, '新增的分块内容');
      expect(kb.lastCreateHeading, '第二章 / 进阶');
      expect(kb.listChunksCalls, listCallsBefore + 1);
      expect(find.byKey(const Key('chunk_add_confirm')), findsNothing);
      expect(find.text('分块（2）'), findsOneWidget);
      expect(find.textContaining('新增的分块内容'), findsOneWidget);
      await unmount(tester);
    });

    testWidgets('chunk edit sheet blocks barrier/back while saving',
        (tester) async {
      final kb = _docRepo(chunks: [
        sampleChunk(id: 'c1', content: '原始内容', contentHash: 'h-c1'),
      ]);
      await _pumpDoc(tester, kb);

      await tester.tap(find.byKey(const Key('chunk_edit_c1')));
      await tester.pumpAndSettle();
      await tester.enterText(
        find.byKey(const Key('chunk_edit_content_field')),
        '保存中的内容',
      );
      await tester.pump();
      kb.pendingChunkUpdate = Completer<void>();
      await tester.tap(find.byKey(const Key('chunk_edit_save')));
      await tester.pump();
      expect(kb.updateChunkCalls, 1);
      expect(
        tester
            .widget<FilledButton>(find.byKey(const Key('chunk_edit_save')))
            .onPressed,
        isNull,
      );
      await tester.tapAt(const Offset(5, 5));
      await tester.pump();
      expect(find.byKey(const Key('chunk_edit_save')), findsOneWidget);
      await tester.binding.handlePopRoute();
      await tester.pump();
      expect(find.byKey(const Key('chunk_edit_save')), findsOneWidget);

      kb.pendingChunkUpdate!.complete();
      kb.pendingChunkUpdate = null;
      await tester.pumpAndSettle();
      expect(find.byKey(const Key('chunk_edit_save')), findsNothing);
      expect(find.textContaining('保存中的内容'), findsOneWidget);
      await unmount(tester);
    });

    testWidgets('retrieval test button navigates to retrieval page', (tester) async {
      final kb = _docRepo(chunks: [
        sampleChunk(id: 'c1', contentHash: 'h-c1'),
      ]);
      await _pumpDoc(tester, kb);

      await tester.tap(find.byKey(const Key('doc_retrieval_test_button')));
      await tester.pumpAndSettle();
      expect(find.byKey(const Key('retrieval_query_field')), findsOneWidget);
      await unmount(tester);
    });

    testWidgets('kb detail row tap opens doc detail and retrieval action opens retrieval page',
        (tester) async {
      final kb = FakeKbRepository()
        ..kbs = [sampleKb()]
        ..documents = [sampleDoc(id: 'd1', title: '产品手册.pdf')]
        ..chunks = [sampleChunk(id: 'c1', contentHash: 'h-c1')];
      await pumpKbApp(tester, kb: kb, location: '/kbs/kb1');

      await tester.tap(find.text('产品手册.pdf'));
      await tester.pumpAndSettle();
      expect(find.byKey(const Key('chunk_add_button')), findsOneWidget);
      expect(find.text('分块（1）'), findsOneWidget);

      await tester.pageBack();
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const Key('kb_retrieval_test_button')));
      await tester.pumpAndSettle();
      expect(find.byKey(const Key('retrieval_query_field')), findsOneWidget);
      await unmount(tester);
    });
  });
}

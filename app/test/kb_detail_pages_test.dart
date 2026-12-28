import 'dart:async';
import 'dart:typed_data';

import 'package:ai_knowledge/core/aether_upload.dart';
import 'package:ai_knowledge/core/api_client.dart';
import 'package:ai_knowledge/features/kb/doc_submit_sheet.dart';
import 'package:ai_knowledge/features/kb/file_picker_service.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'kb_test_helpers.dart';

void main() {
  group('知识库详情', () {
    testWidgets('renders document statuses/errors and retry calls repository',
        (tester) async {
      final kb = FakeKbRepository()
        ..kbs = [sampleKb()]
        ..documents = [
          sampleDoc(id: 'd0', title: '待处理文档', status: 0),
          sampleDoc(id: 'd1', title: '解析中文档', status: 1),
          sampleDoc(id: 'd2', title: '索引中文档', status: 2),
          sampleDoc(id: 'd3', title: '就绪文档', status: 3),
          sampleDoc(
            id: 'd4',
            title: '失败文档',
            status: 4,
            error: '解析失败：文件损坏',
          ),
        ];
      final app = await pumpKbApp(tester, kb: kb, location: '/kbs/kb1');

      expect(find.text('待处理'), findsOneWidget);
      expect(find.text('解析中'), findsOneWidget);
      expect(find.text('索引中'), findsOneWidget);
      expect(find.text('就绪'), findsOneWidget);
      expect(find.text('失败'), findsOneWidget);
      expect(find.text('解析失败：文件损坏'), findsOneWidget);
      expect(find.byKey(const Key('doc_retry_d4')), findsOneWidget);
      expect(find.byKey(const Key('doc_retry_d3')), findsNothing);

      await tester.tap(find.byKey(const Key('doc_retry_d4')));
      await tester.pumpAndSettle();

      expect(app.kb.retryDocCalls, 1);
      expect(app.kb.lastDocId, 'd4');
      expect(find.text('失败'), findsNothing);
      expect(find.text('待处理'), findsNWidgets(2));
      await unmount(tester);
    });

    testWidgets('reindex document requires confirmation and cancel is no-op',
        (tester) async {
      final kb = FakeKbRepository()
        ..kbs = [sampleKb()]
        ..documents = [sampleDoc(id: 'd1', title: '产品手册.pdf', status: 3)];
      final app = await pumpKbApp(tester, kb: kb, location: '/kbs/kb1');

      await tester.tap(find.byKey(const Key('doc_reindex_d1')));
      await tester.pumpAndSettle();
      expect(find.text('重建文档索引'), findsOneWidget);

      await tester.tap(find.byKey(const Key('doc_reindex_cancel')));
      await tester.pumpAndSettle();
      expect(kb.reindexDocCalls, 0);

      await tester.tap(find.byKey(const Key('doc_reindex_d1')));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const Key('doc_reindex_confirm')));
      await tester.pumpAndSettle();
      expect(app.kb.reindexDocCalls, 1);
      expect(app.kb.lastDocId, 'd1');
      await unmount(tester);
    });

    testWidgets('delete document dialog shows title and cancel does not delete',
        (tester) async {
      final kb = FakeKbRepository()
        ..kbs = [sampleKb()]
        ..documents = [
          sampleDoc(id: 'd1', title: '产品手册.pdf', status: 3, chunkCount: 7),
        ];
      final app = await pumpKbApp(tester, kb: kb, location: '/kbs/kb1');

      await tester.tap(find.byKey(const Key('doc_delete_d1')));
      await tester.pumpAndSettle();
      expect(find.text('删除文档'), findsOneWidget);
      final dialog = find.byType(AlertDialog);
      expect(
        find.descendant(of: dialog, matching: find.textContaining('产品手册.pdf')),
        findsOneWidget,
      );
      expect(
        find.descendant(of: dialog, matching: find.textContaining('7 个分块')),
        findsOneWidget,
      );

      await tester.tap(find.byKey(const Key('doc_delete_cancel')));
      await tester.pumpAndSettle();
      expect(kb.deleteDocCalls, 0);
      expect(find.byKey(const Key('doc_item_d1')), findsOneWidget);

      await tester.tap(find.byKey(const Key('doc_delete_d1')));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const Key('doc_delete_confirm')));
      await tester.pumpAndSettle();
      expect(app.kb.deleteDocCalls, 1);
      expect(app.kb.lastDocId, 'd1');
      expect(find.byKey(const Key('doc_item_d1')), findsNothing);
      await unmount(tester);
    });

    testWidgets('polls document list every 3 seconds while visible', (tester) async {
      final kb = FakeKbRepository()
        ..kbs = [sampleKb()]
        ..documents = [sampleDoc(id: 'd1', title: '轮询文档', status: 0)];
      await pumpKbApp(tester, kb: kb, location: '/kbs/kb1');
      expect(find.text('待处理'), findsOneWidget);
      expect(kb.listDocsCalls, 1);

      kb.documents = [sampleDoc(id: 'd1', title: '轮询文档', status: 3, chunkCount: 4)];
      await tester.pump(const Duration(seconds: 3));
      await tester.pump();
      await tester.pump();
      expect(kb.listDocsCalls, 2);
      expect(find.text('就绪'), findsOneWidget);

      // While the submit sheet covers the page, polling pauses.
      await tester.tap(find.byKey(const Key('kb_detail_submit')));
      await tester.pumpAndSettle();
      final callsWithSheet = kb.listDocsCalls;
      await tester.pump(const Duration(seconds: 3));
      await tester.pump();
      expect(kb.listDocsCalls, callsWithSheet);

      await tester.tap(find.byKey(const Key('doc_sheet_close')));
      await tester.pumpAndSettle();
      await unmount(tester);
    });

    testWidgets('load more appends next page honoring page/size and dedupes',
        (tester) async {
      final kb = FakeKbRepository()
        ..kbs = [sampleKb()]
        ..documents = [
          for (var i = 0; i < 51; i++)
            sampleDoc(id: 'd$i', title: '文档 $i', status: 3),
        ];
      await pumpKbApp(tester, kb: kb, location: '/kbs/kb1');
      expect(kb.listDocsCalls, 1);
      expect(kb.lastDocPage, 1);
      expect(kb.lastDocSize, 50);
      expect(find.text('文档（51）'), findsOneWidget);

      kb.documents.insert(
        0,
        sampleDoc(id: 'dnew', title: '新文档', status: 3),
      );
      await tester.scrollUntilVisible(
        find.byKey(const Key('kb_detail_load_more')),
        500,
      );
      await tester.tap(find.byKey(const Key('kb_detail_load_more')));
      await tester.pumpAndSettle();
      expect(kb.listDocsCalls, 2);
      expect(kb.lastDocPage, 2);
      expect(kb.lastDocSize, 50);

      await tester.scrollUntilVisible(
        find.byKey(const Key('doc_item_d50')),
        200,
      );
      expect(find.byKey(const Key('doc_item_d49')), findsOneWidget);
      expect(find.byKey(const Key('doc_item_d50')), findsOneWidget);
      tester
          .state<ScrollableState>(find.byType(Scrollable).first)
          .position
          .jumpTo(0);
      await tester.pump();
      expect(find.text('文档（52）'), findsOneWidget);
      await unmount(tester);
    });

    testWidgets('polling refreshes loaded pages and keeps appended documents',
        (tester) async {
      final kb = FakeKbRepository()
        ..kbs = [sampleKb()]
        ..documents = [
          for (var i = 0; i < 51; i++)
            sampleDoc(id: 'd$i', title: '文档 $i', status: 3),
        ];
      await pumpKbApp(tester, kb: kb, location: '/kbs/kb1');
      await tester.scrollUntilVisible(
        find.byKey(const Key('kb_detail_load_more')),
        500,
      );
      await tester.tap(find.byKey(const Key('kb_detail_load_more')));
      await tester.pumpAndSettle();
      expect(kb.listDocsCalls, 2);
      await tester.scrollUntilVisible(
        find.byKey(const Key('doc_item_d50')),
        200,
      );
      expect(find.text('文档 50'), findsOneWidget);

      kb.documents = [
        for (var i = 0; i < 51; i++)
          sampleDoc(
            id: 'd$i',
            title: i == 50 ? '刷新后的文档' : '文档 $i',
            status: 3,
          ),
      ];
      await tester.pump(const Duration(seconds: 3));
      await tester.pump();
      await tester.pump();
      await tester.pump();
      await tester.pump();
      expect(kb.listDocsCalls, 4);
      expect(kb.lastDocPage, 2);
      expect(kb.lastDocSize, 50);
      expect(find.text('刷新后的文档'), findsOneWidget);
      expect(find.byKey(const Key('doc_item_d50')), findsOneWidget);
      await unmount(tester);
    });
  });

  group('提交知识面板', () {
    Future<FakeKbRepository> openDetailSheet(WidgetTester tester) async {
      final kb = FakeKbRepository()
        ..kbs = [sampleKb()]
        ..documents = [];
      await pumpKbApp(tester, kb: kb, location: '/kbs/kb1');
      await tester.tap(find.byKey(const Key('kb_detail_submit')));
      await tester.pumpAndSettle();
      return kb;
    }

    testWidgets('URL validation rejects invalid links without request',
        (tester) async {
      final kb = await openDetailSheet(tester);
      await tester.tap(find.byKey(const Key('doc_mode_url')));
      await tester.pumpAndSettle();

      await tester.enterText(
        find.byKey(const Key('doc_url_field')),
        'ftp://example.com/file',
      );
      await tester.tap(find.byKey(const Key('doc_submit_button')));
      await tester.pump();
      expect(find.text('请输入合法的 http 或 https 链接'), findsOneWidget);
      expect(kb.submitCalls, 0);

      await tester.enterText(find.byKey(const Key('doc_url_field')), '');
      await tester.tap(find.byKey(const Key('doc_submit_button')));
      await tester.pump();
      expect(find.text('请输入 URL'), findsOneWidget);
      expect(kb.submitCalls, 0);

      await tester.enterText(
        find.byKey(const Key('doc_url_field')),
        '  https://example.com/page  ',
      );
      await tester.tap(find.byKey(const Key('doc_submit_button')));
      await tester.pumpAndSettle();

      expect(kb.submitUrlCalls, 1);
      expect(kb.lastKbId, 'kb1');
      expect(kb.lastUrl, 'https://example.com/page');
      expect(find.byKey(const Key('doc_url_field')), findsNothing);
      expect(kb.listDocsCalls, 2);
      await unmount(tester);
    });

    testWidgets('QA and note validate non-empty fields then submit', (tester) async {
      final kb = await openDetailSheet(tester);
      await tester.tap(find.byKey(const Key('doc_mode_qa')));
      await tester.pumpAndSettle();

      await tester.tap(find.byKey(const Key('doc_submit_button')));
      await tester.pump();
      expect(find.text('请输入问题'), findsOneWidget);
      expect(find.text('请输入答案'), findsOneWidget);
      expect(kb.submitCalls, 0);

      await tester.enterText(
        find.byKey(const Key('doc_question_field')),
        '  如何重置密码  ',
      );
      await tester.enterText(
        find.byKey(const Key('doc_answer_field')),
        '  在设置页点击重置  ',
      );
      await tester.tap(find.byKey(const Key('doc_submit_button')));
      await tester.pumpAndSettle();
      expect(kb.submitQaCalls, 1);
      expect(kb.lastQuestion, '如何重置密码');
      expect(kb.lastAnswer, '在设置页点击重置');
      expect(find.byKey(const Key('doc_question_field')), findsNothing);

      await tester.tap(find.byKey(const Key('kb_detail_submit')));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const Key('doc_mode_note')));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const Key('doc_submit_button')));
      await tester.pump();
      expect(find.text('请输入笔记内容'), findsOneWidget);
      expect(kb.submitNoteCalls, 0);

      await tester.enterText(
        find.byKey(const Key('doc_note_title_field')),
        '  标题  ',
      );
      await tester.enterText(
        find.byKey(const Key('doc_note_content_field')),
        '  内容正文  ',
      );
      await tester.tap(find.byKey(const Key('doc_submit_button')));
      await tester.pumpAndSettle();
      expect(kb.submitNoteCalls, 1);
      expect(kb.lastNoteTitle, '标题');
      expect(kb.lastNoteContent, '内容正文');
      await unmount(tester);
    });

    testWidgets('file pick preflight rejects bad extension; valid file submits',
        (tester) async {
      final kb = FakeKbRepository()
        ..kbs = [sampleKb()]
        ..documents = [];
      final app = await pumpKbApp(tester, kb: kb, location: '/kbs/kb1');
      app.picker.next = PickedFile(
        name: 'evil.exe',
        bytes: Uint8List.fromList([1, 2, 3]),
      );
      await tester.tap(find.byKey(const Key('kb_detail_submit')));
      await tester.pumpAndSettle();

      await tester.tap(find.byKey(const Key('doc_pick_file')));
      await tester.pumpAndSettle();
      expect(find.byKey(const Key('doc_file_error')), findsOneWidget);
      expect(find.byKey(const Key('doc_picked_file')), findsNothing);
      expect(kb.submitFileCalls, 0);

      app.picker.next = PickedFile(
        name: '手册.md',
        bytes: Uint8List.fromList([1, 2, 3, 4]),
      );
      await tester.tap(find.byKey(const Key('doc_pick_file')));
      await tester.pumpAndSettle();
      expect(find.byKey(const Key('doc_picked_file')), findsOneWidget);
      expect(find.byKey(const Key('doc_file_error')), findsNothing);

      await tester.tap(find.byKey(const Key('doc_submit_button')));
      await tester.pumpAndSettle();
      expect(kb.submitFileCalls, 1);
      expect(kb.lastKbId, 'kb1');
      expect(kb.lastFileName, '手册.md');
      expect(kb.lastFileBytes, [1, 2, 3, 4]);
      expect(find.byKey(const Key('doc_picked_file')), findsNothing);
      await unmount(tester);
    });

    testWidgets('submit failure keeps input and shows readable retry error',
        (tester) async {
      final kb = await openDetailSheet(tester);
      await tester.tap(find.byKey(const Key('doc_mode_url')));
      await tester.pumpAndSettle();
      await tester.enterText(
        find.byKey(const Key('doc_url_field')),
        'https://example.com/page',
      );
      kb.submitError = const ApiException(409, 'kb.duplicate_document', '知识库中已存在相同内容的文档');
      await tester.tap(find.byKey(const Key('doc_submit_button')));
      await tester.pumpAndSettle();

      expect(kb.submitUrlCalls, 1);
      expect(find.text('知识库中已存在相同内容的文档'), findsOneWidget);
      expect(find.text('https://example.com/page'), findsOneWidget);
      expect(
        tester
            .widget<FilledButton>(find.byKey(const Key('doc_submit_button')))
            .onPressed,
        isNotNull,
      );

      kb.submitError = null;
      await tester.tap(find.byKey(const Key('doc_submit_button')));
      await tester.pumpAndSettle();
      expect(kb.submitUrlCalls, 2);
      await unmount(tester);
    });

    testWidgets('picker preflight failure shows readable error and no picked file',
        (tester) async {
      final kb = FakeKbRepository()
        ..kbs = [sampleKb()]
        ..documents = [];
      final app = await pumpKbApp(tester, kb: kb, location: '/kbs/kb1');
      app.picker.error = const UploadException('文件大小不能超过 50 MB');
      await tester.tap(find.byKey(const Key('kb_detail_submit')));
      await tester.pumpAndSettle();

      await tester.tap(find.byKey(const Key('doc_pick_file')));
      await tester.pumpAndSettle();
      expect(find.byKey(const Key('doc_file_error')), findsOneWidget);
      expect(find.text('文件大小不能超过 50 MB'), findsOneWidget);
      expect(find.byKey(const Key('doc_picked_file')), findsNothing);
      expect(kb.submitFileCalls, 0);
      await unmount(tester);
    });

    testWidgets('dragging sheet down while submitting does not dismiss it',
        (tester) async {
      final kb = FakeKbRepository()
        ..kbs = [sampleKb()]
        ..documents = []
        ..pendingSubmit = Completer<void>();
      final app = await pumpKbApp(tester, kb: kb, location: '/kbs/kb1');
      app.picker.next = PickedFile(
        name: '手册.md',
        bytes: Uint8List.fromList([1, 2, 3, 4]),
      );
      await tester.tap(find.byKey(const Key('kb_detail_submit')));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const Key('doc_pick_file')));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const Key('doc_submit_button')));
      await tester.pump();
      expect(find.byKey(const Key('doc_upload_progress')), findsOneWidget);

      await tester.drag(find.byType(DocSubmitSheet), const Offset(0, 500));
      await tester.pumpAndSettle();
      expect(find.byKey(const Key('doc_submit_button')), findsOneWidget);
      expect(find.text('正在上传/提交'), findsNothing);
      expect(kb.submitFileCalls, 1);

      kb.pendingSubmit!.complete();
      await tester.pumpAndSettle();
      await unmount(tester);
    });
  });
}

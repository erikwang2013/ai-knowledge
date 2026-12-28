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
  group('文档详情分页、轮询与刷新', () {
    testWidgets('pagination keeps page state and loads next page using total', (tester) async {
      final kb = _docRepo(chunks: [
        for (var i = 0; i < 51; i++)
          sampleChunk(id: 'c$i', ordinal: i, content: '分块内容 $i', contentHash: 'h-c$i'),
      ]);
      await _pumpDoc(tester, kb);
      expect(find.text('分块（51）'), findsOneWidget);
      expect(kb.listChunksCalls, 1);
      expect(kb.lastChunkPage, 1);
      expect(kb.lastChunkSize, 50);

      await tester.scrollUntilVisible(find.byKey(const Key('chunk_page_next')), 500);
      expect(find.text('第 1 / 2 页'), findsOneWidget);
      expect(
        tester.widget<TextButton>(find.byKey(const Key('chunk_page_prev'))).onPressed,
        isNull,
      );

      await tester.tap(find.byKey(const Key('chunk_page_next')));
      await tester.pumpAndSettle();
      expect(kb.listChunksCalls, 2);
      expect(kb.lastChunkPage, 2);
      expect(find.text('第 2 / 2 页'), findsOneWidget);
      expect(find.text('分块（51）'), findsOneWidget);
      await tester.scrollUntilVisible(find.byKey(const Key('chunk_item_c50')), 500);
      expect(find.byKey(const Key('chunk_item_c50')), findsOneWidget);
      expect(find.byKey(const Key('chunk_item_c0')), findsNothing);
      await unmount(tester);
    });

    testWidgets('polls processing document and chunks until ready, then stops',
        (tester) async {
      final kb = _docRepo(
        doc: sampleDoc(id: 'd1', title: '处理中文档', status: 1),
        chunks: const [],
      );
      await _pumpDoc(tester, kb);
      expect(
        tester.widget<Text>(find.byKey(const Key('doc_detail_status'))).data,
        '解析中',
      );
      expect(kb.listChunksCalls, 1);

      kb.documents = [
        sampleDoc(id: 'd1', title: '处理中文档', status: 3, chunkCount: 1),
      ];
      kb.chunks = [
        sampleChunk(id: 'c1', content: '轮询后出现', contentHash: 'h-c1'),
      ];
      await tester.pump(const Duration(seconds: 3));
      await tester.pump();
      await tester.pump();
      await tester.pump();
      expect(
        tester.widget<Text>(find.byKey(const Key('doc_detail_status'))).data,
        '就绪',
      );
      expect(find.textContaining('轮询后出现'), findsOneWidget);
      expect(kb.listChunksCalls, 2);
      expect(find.byType(CircularProgressIndicator), findsNothing);

      await tester.pump(const Duration(seconds: 3));
      await tester.pump();
      expect(kb.listChunksCalls, 2);
      await unmount(tester);
    });

    testWidgets('pull to refresh silently reloads document and chunks',
        (tester) async {
      final kb = _docRepo(chunks: [
        sampleChunk(id: 'c1', content: '旧内容', contentHash: 'h-c1'),
      ]);
      await _pumpDoc(tester, kb);
      kb.documents = [sampleDoc(id: 'd1', title: '刷新标题', status: 3)];
      kb.chunks = [
        sampleChunk(id: 'c0', content: '下拉刷新内容', contentHash: 'h-c0'),
      ];

      await tester.fling(find.text('产品手册.pdf'), const Offset(0, 600), 1000);
      await tester.pump();
      await tester.pump(const Duration(seconds: 1));
      await tester.pump(const Duration(seconds: 1));
      await tester.pump(const Duration(seconds: 1));
      expect(kb.listChunksCalls, 2);
      expect(find.textContaining('下拉刷新内容'), findsOneWidget);
      expect(find.text('刷新标题'), findsOneWidget);
      await unmount(tester);
    });

  });
}

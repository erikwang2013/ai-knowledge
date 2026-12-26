import 'dart:async';

import 'package:ai_knowledge/core/api_client.dart';
import 'package:ai_knowledge/features/kb/models.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'kb_test_helpers.dart';

RetrievalTestResult _sampleResult() => const RetrievalTestResult(
      results: [
        RetrievalResult(
          chunkId: 'c1',
          docId: 'd1',
          docTitle: '产品手册.pdf',
          content: '在设置页点击重置密码按钮',
          headingPath: '第一章 / 概述',
          score: 0.87654,
        ),
        RetrievalResult(
          chunkId: 'c2',
          docId: 'd2',
          docTitle: 'FAQ.md',
          content: '常见问题列表',
          headingPath: '',
          score: 0.5,
        ),
      ],
      timings: RetrievalTimings(embedMs: 12, searchMs: 34, fetchMs: 5, totalMs: 51),
    );

Future<FakeKbRepository> _pumpRetrieval(
  WidgetTester tester, {
  FakeKbRepository? kb,
}) async {
  final app = await pumpKbApp(
    tester,
    kb: kb ?? FakeKbRepository(),
    location: '/kbs/kb1/retrieval-test',
  );
  return app.kb;
}

void main() {
  group('检索测试页', () {
    testWidgets('blank query disables submit; results show score, fields and timings',
        (tester) async {
      final kb = await _pumpRetrieval(tester);
      expect(
        tester.widget<FilledButton>(find.byKey(const Key('retrieval_submit_button'))).onPressed,
        isNull,
      );

      await tester.enterText(find.byKey(const Key('retrieval_query_field')), '   ');
      await tester.pump();
      expect(
        tester.widget<FilledButton>(find.byKey(const Key('retrieval_submit_button'))).onPressed,
        isNull,
      );

      kb.retrieveResponse = _sampleResult();
      await tester.enterText(find.byKey(const Key('retrieval_query_field')), '  如何重置密码  ');
      await tester.pump();
      expect(
        tester.widget<FilledButton>(find.byKey(const Key('retrieval_submit_button'))).onPressed,
        isNotNull,
      );

      await tester.tap(find.byKey(const Key('retrieval_submit_button')));
      await tester.pumpAndSettle();
      expect(kb.retrieveCalls, 1);
      expect(kb.lastRetrieveKbId, 'kb1');
      expect(kb.lastQuery, '如何重置密码');
      expect(kb.lastTopK, 6);

      expect(find.text('0.8765'), findsOneWidget);
      expect(find.text('0.5000'), findsOneWidget);
      expect(find.text('产品手册.pdf'), findsOneWidget);
      expect(find.text('FAQ.md'), findsOneWidget);
      expect(find.text('第一章 / 概述'), findsOneWidget);
      expect(find.textContaining('在设置页点击重置密码按钮'), findsOneWidget);
      final timings = tester.widget<Text>(find.byKey(const Key('retrieval_timings'))).data!;
      expect(timings, contains('embed 12 ms'));
      expect(timings, contains('search 34 ms'));
      expect(timings, contains('fetch 5 ms'));
      expect(timings, contains('total 51 ms'));

      await tester.tap(find.byKey(const Key('retrieval_top_k')));
      await tester.pumpAndSettle();
      await tester.tap(find.text('10').last);
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const Key('retrieval_submit_button')));
      await tester.pumpAndSettle();
      expect(kb.retrieveCalls, 2);
      expect(kb.lastTopK, 10);
      expect(
        tester.widget<DropdownButton<int>>(find.byKey(const Key('retrieval_top_k'))).value,
        10,
      );
      await unmount(tester);
    });

    testWidgets('empty results show hint; errors show readable message and clear results',
        (tester) async {
      final kb = await _pumpRetrieval(tester);
      kb.retrieveResponse = const RetrievalTestResult(
        results: [],
        timings: RetrievalTimings(embedMs: 1, searchMs: 2, fetchMs: 3, totalMs: 6),
      );
      await tester.enterText(find.byKey(const Key('retrieval_query_field')), '不存在的内容');
      await tester.pump();
      await tester.tap(find.byKey(const Key('retrieval_submit_button')));
      await tester.pumpAndSettle();
      expect(find.text('未找到相关内容'), findsOneWidget);
      expect(find.byKey(const Key('retrieval_timings')), findsOneWidget);

      kb.retrieveError = const ApiException(400, 'kb.embedding_model_invalid', '嵌入模型不存在或不可用');
      await tester.tap(find.byKey(const Key('retrieval_submit_button')));
      await tester.pumpAndSettle();
      expect(find.text('嵌入模型不存在或不可用'), findsOneWidget);
      expect(find.text('未找到相关内容'), findsNothing);
      expect(find.byKey(const Key('retrieval_timings')), findsNothing);

      kb.retrieveError = const ApiException(400, 'retrieval.invalid_config', 'top_k 不能超过 100');
      await tester.tap(find.byKey(const Key('retrieval_submit_button')));
      await tester.pumpAndSettle();
      expect(find.text('top_k 不能超过 100'), findsOneWidget);

      kb.retrieveError = Exception('boom');
      await tester.tap(find.byKey(const Key('retrieval_submit_button')));
      await tester.pumpAndSettle();
      expect(find.text('网络错误，请检查网络后重试'), findsOneWidget);
      await unmount(tester);
    });

    testWidgets('submit is disabled while request is in flight', (tester) async {
      final kb = await _pumpRetrieval(tester);
      kb.pendingRetrieve = Completer<void>();
      kb.retrieveResponse = _sampleResult();
      await tester.enterText(find.byKey(const Key('retrieval_query_field')), '密码');
      await tester.pump();
      await tester.tap(find.byKey(const Key('retrieval_submit_button')));
      await tester.pumpAndSettle();
      expect(kb.retrieveCalls, 1);
      expect(
        tester.widget<FilledButton>(find.byKey(const Key('retrieval_submit_button'))).onPressed,
        isNull,
      );
      expect(find.text('检索中…'), findsOneWidget);
      expect(
        tester.widget<DropdownButton<int>>(find.byKey(const Key('retrieval_top_k'))).onChanged,
        isNull,
      );

      kb.pendingRetrieve!.complete();
      kb.pendingRetrieve = null;
      await tester.pumpAndSettle();
      expect(find.text('0.8765'), findsOneWidget);
      expect(find.text('检索中…'), findsNothing);
      await unmount(tester);
    });
  });
}

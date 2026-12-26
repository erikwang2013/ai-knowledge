import 'dart:async';
import 'dart:typed_data';

import 'package:ai_knowledge/core/session.dart';
import 'package:ai_knowledge/features/kb/doc_submit_sheet.dart';
import 'package:ai_knowledge/features/kb/file_picker_service.dart';
import 'package:ai_knowledge/features/kb/kb_repository.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

import 'kb_test_helpers.dart';

void main() {
  group('submit sheet', () {
    Future<FakeFilePicker> pumpSheetHost(
      WidgetTester tester,
      FakeKbRepository kb, {
      PickedFile? file,
    }) async {
      final session = await newTestSession();
      final picker = FakeFilePicker()..next = file;
      await tester.pumpWidget(
        ProviderScope(
          overrides: [
            sessionProvider.overrideWithValue(session),
            kbRepositoryProvider.overrideWithValue(kb),
            filePickerServiceProvider.overrideWithValue(picker),
          ],
          child: MaterialApp(
            home: Builder(
              builder: (context) => Scaffold(
                body: Center(
                  child: ElevatedButton(
                    key: const Key('open_sheet'),
                    onPressed: () => showModalBottomSheet<bool>(
                      context: context,
                      isScrollControlled: true,
                      builder: (_) => const DocSubmitSheet(kbId: 'kb1'),
                    ),
                    child: const Text('open'),
                  ),
                ),
              ),
            ),
          ),
        ),
      );
      await tester.tap(find.byKey(const Key('open_sheet')));
      await tester.pumpAndSettle();
      return picker;
    }

    testWidgets('rapid double-tap submit triggers only one upload', (tester) async {
      final kb = FakeKbRepository()..pendingSubmit = Completer<void>();
      await pumpSheetHost(
        tester,
        kb,
        file: PickedFile(name: 'doc.md', bytes: Uint8List.fromList([1, 2, 3, 4])),
      );
      await tester.tap(find.byKey(const Key('doc_pick_file')));
      await tester.pumpAndSettle();
      expect(find.byKey(const Key('doc_picked_file')), findsOneWidget);

      await tester.tap(find.byKey(const Key('doc_submit_button')));
      await tester.tap(find.byKey(const Key('doc_submit_button')));
      await tester.pump();

      expect(kb.submitFileCalls, 1);
      expect(
        tester
            .widget<FilledButton>(find.byKey(const Key('doc_submit_button')))
            .onPressed,
        isNull,
      );

      kb.pendingSubmit!.complete();
      await tester.pumpAndSettle();
      expect(kb.submitFileCalls, 1);
    });

    testWidgets('leaving while uploading confirms and cancel keeps state',
        (tester) async {
      final kb = FakeKbRepository()..pendingSubmit = Completer<void>();
      await pumpSheetHost(
        tester,
        kb,
        file: PickedFile(name: 'doc.md', bytes: Uint8List.fromList([1, 2, 3, 4])),
      );
      await tester.tap(find.byKey(const Key('doc_pick_file')));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const Key('doc_submit_button')));
      await tester.pump();
      expect(find.byKey(const Key('doc_upload_progress')), findsOneWidget);

      await tester.tap(find.byKey(const Key('doc_sheet_close')));
      await tester.pumpAndSettle();
      expect(find.text('正在上传/提交'), findsOneWidget);

      await tester.tap(find.byKey(const Key('doc_leave_cancel')));
      await tester.pump();
      await tester.pump();
      expect(find.byKey(const Key('doc_submit_button')), findsOneWidget);
      expect(kb.submitFileCalls, 1);

      kb.pendingSubmit!.complete();
      await tester.pumpAndSettle();
      expect(kb.submitFileCalls, 1);
    });
  });
}

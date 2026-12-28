import 'package:ai_knowledge/features/auth/auth_repository.dart';
import 'package:ai_knowledge/features/auth/captcha_field.dart';
import 'package:flutter/material.dart';
import 'package:flutter/semantics.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import 'captcha_test_helpers.dart';

class _FakeCaptchaRepository implements AuthRepository {
  _FakeCaptchaRepository({required this.info, this.error, this.failures = 0});

  CaptchaInfo info;
  Object? error;
  int failures;
  int fetchCalls = 0;

  @override
  Future<CaptchaInfo> fetchCaptcha() async {
    fetchCalls++;
    if (error != null && fetchCalls <= failures) throw error!;
    return info;
  }

  @override
  Future<void> login({
    required String username,
    required String password,
    required String captchaId,
    required Object? captcha,
  }) async =>
      throw UnimplementedError();

  @override
  Future<void> register({
    required String username,
    required String password,
    required String captchaId,
    required Object? captcha,
  }) async =>
      throw UnimplementedError();

  @override
  Future<MeData> fetchMe() async => throw UnimplementedError();

  @override
  Future<void> logout() async => throw UnimplementedError();
}

CaptchaInfo _sliderInfo() => CaptchaInfo(
      enabled: true,
      captchaId: 'slider-1',
      type: 'slider',
      image: captchaPngDataUri(300, 200),
      extra: {
        'puzzle': captchaPngDataUri(50, 50),
        'puzzle_w': 50,
        'puzzle_h': 50,
      },
    );

CaptchaInfo _rotateInfo() => CaptchaInfo(
      enabled: true,
      captchaId: 'rotate-1',
      type: 'rotate',
      image: captchaPngDataUri(200, 200),
      extra: const {},
    );

CaptchaInfo _clickInfo() => CaptchaInfo(
      enabled: true,
      captchaId: 'click-1',
      type: 'click',
      image: captchaPngDataUri(300, 200),
      extra: {
        'texts': [
          {'text': '云', 'order': 1},
          {'text': '风', 'order': 2},
        ],
      },
    );

Future<({List<CaptchaInput> inputs, _FakeCaptchaRepository repo})>
    _pumpCaptcha(
  WidgetTester tester, {
  required CaptchaInfo info,
  double width = 300,
  Object? error,
  int failures = 0,
}) async {
  final inputs = <CaptchaInput>[];
  final repo = _FakeCaptchaRepository(
    info: info,
    error: error,
    failures: failures,
  );
  await tester.pumpWidget(
    MaterialApp(
      home: Scaffold(
        body: Center(
          child: SizedBox(
            width: width,
            child: SingleChildScrollView(
              child: CaptchaField(
                repository: repo,
                onChanged: inputs.add,
              ),
            ),
          ),
        ),
      ),
    ),
  );
  await tester.pumpAndSettle();
  return (inputs: inputs, repo: repo);
}

void main() {
  testWidgets('slider drag submits SliderWithTrail in scaled image pixels',
      (tester) async {
    // 宽度 150 对 300px 原图 ⇒ scale=0.5，拖动 40 显示像素 = 80 图片像素。
    final result = await _pumpCaptcha(tester, info: _sliderInfo(), width: 150);
    expect(find.byKey(const Key('captcha_answer')), findsOneWidget);
    expect(find.byKey(const Key('captcha_slider_piece')), findsOneWidget);

    await tester.drag(
      find.byKey(const Key('captcha_slider_piece')),
      const Offset(40, 0),
    );
    await tester.pumpAndSettle();

    final input = result.inputs.last;
    expect(input.enabled, isTrue);
    expect(input.captchaId, 'slider-1');
    final answer = Map<String, dynamic>.from(input.captcha as Map);
    expect(answer.keys, ['SliderWithTrail']);
    final payload = Map<String, dynamic>.from(
      answer['SliderWithTrail'] as Map,
    );
    expect(payload['x'], closeTo(80, 0.01));
    expect(payload['duration_ms'], isA<int>());
    final trail = payload['trail'] as List;
    expect(trail.length, greaterThanOrEqualTo(2));
    for (final sample in trail) {
      expect(sample, hasLength(3));
    }
    final first = trail.first as List;
    final last = trail.last as List;
    expect((last[0] as num) - (first[0] as num), closeTo(80, 0.01));
  });

  testWidgets('rotate drag submits Rotate angle compensated for display rotation',
      (tester) async {
    final result = await _pumpCaptcha(tester, info: _rotateInfo(), width: 200);
    final box = find.byKey(const Key('captcha_rotate_image'));
    expect(box, findsOneWidget);
    expect(find.byKey(const Key('captcha_answer')), findsOneWidget);

    final center = tester.getCenter(box);
    final gesture = await tester.startGesture(center + const Offset(60, 0));
    await gesture.moveTo(center + const Offset(0, 60));
    await gesture.up();
    await tester.pumpAndSettle();

    final input = result.inputs.last;
    expect(input.captchaId, 'rotate-1');
    expect(input.captcha, {'Rotate': 270.0});
  });

  testWidgets('click taps map to image pixels, submit in order, and support undo',
      (tester) async {
    // 宽度 150 对 300x200 原图 ⇒ scale=0.5，显示坐标 ×2 = 图片像素。
    final result = await _pumpCaptcha(tester, info: _clickInfo(), width: 150);
    final box = find.byKey(const Key('captcha_click_image'));
    await tester.tapAt(tester.getTopLeft(box) + const Offset(30, 40));
    await tester.pump();
    expect(result.inputs.last.hasAnswer, isFalse);
    expect(result.inputs.last.captcha, isNull);

    // 首次点击后撤销按钮出现可能改变布局，重新取图块原点。
    await tester.tapAt(tester.getTopLeft(box) + const Offset(90, 60));
    await tester.pumpAndSettle();
    expect(result.inputs.last.captchaId, 'click-1');
    expect(result.inputs.last.captcha, {
      'Click': [
        [60.0, 80.0],
        [180.0, 120.0],
      ],
    });

    await tester.tap(find.byKey(const Key('captcha_undo')));
    await tester.pump();
    expect(result.inputs.last.hasAnswer, isFalse);
    expect(result.inputs.last.captcha, isNull);
  });

  testWidgets('slider supports keyboard adjustment and semantics',
      (tester) async {
    final semantics = tester.ensureSemantics();
    final result = await _pumpCaptcha(tester, info: _sliderInfo(), width: 150);
    Focus.of(
      tester.element(find.byKey(const Key('captcha_slider_piece'))),
    ).requestFocus();
    await tester.pump();

    await tester.sendKeyEvent(LogicalKeyboardKey.arrowRight);
    await tester.pump();
    final payload = Map<String, dynamic>.from(
      (result.inputs.last.captcha as Map)['SliderWithTrail'] as Map,
    );
    expect(payload['x'], 10.0);
    expect(payload['trail'] as List, hasLength(5));
    expect(payload['duration_ms'], 600);

    await tester.sendKeyEvent(LogicalKeyboardKey.end);
    await tester.pump();
    final endPayload = Map<String, dynamic>.from(
      (result.inputs.last.captcha as Map)['SliderWithTrail'] as Map,
    );
    expect(endPayload['x'], 250.0);

    final data = tester
        .getSemantics(find.byKey(const Key('captcha_slider_semantics')))
        .getSemanticsData();
    expect(data.label, '滑块验证码');
    expect(data.value, '拼图位置 250');
    expect(data.hint, contains('方向键'));
    expect(data.hasAction(SemanticsAction.increase), isTrue);
    expect(data.hasAction(SemanticsAction.decrease), isTrue);
    semantics.dispose();
  });

  testWidgets('rotate supports keyboard rotation and semantics', (tester) async {
    final semantics = tester.ensureSemantics();
    final result = await _pumpCaptcha(tester, info: _rotateInfo(), width: 200);
    Focus.of(
      tester.element(find.byKey(const Key('captcha_rotate_image'))),
    ).requestFocus();
    await tester.pump();

    await tester.sendKeyEvent(LogicalKeyboardKey.arrowRight);
    await tester.pump();
    expect(result.inputs.last.captcha, {'Rotate': 355.0});
    await tester.sendKeyEvent(LogicalKeyboardKey.home);
    await tester.pump();
    expect(result.inputs.last.captcha, {'Rotate': 0.0});
    await tester.sendKeyEvent(LogicalKeyboardKey.end);
    await tester.pump();
    expect(result.inputs.last.captcha, {'Rotate': 180.0});

    final data = tester
        .getSemantics(find.byKey(const Key('captcha_rotate_semantics')))
        .getSemanticsData();
    expect(data.label, '旋转验证码');
    expect(data.value, contains('度'));
    expect(data.hasAction(SemanticsAction.increase), isTrue);
    expect(data.hasAction(SemanticsAction.decrease), isTrue);
    semantics.dispose();
  });

  testWidgets('click supports keyboard reticle, selection, undo and semantics',
      (tester) async {
    final semantics = tester.ensureSemantics();
    final result = await _pumpCaptcha(tester, info: _clickInfo(), width: 150);
    Focus.of(
      tester.element(find.byKey(const Key('captcha_click_image'))),
    ).requestFocus();
    await tester.pump();
    await tester.pump();
    expect(find.byKey(const Key('captcha_click_reticle')), findsOneWidget);

    await tester.sendKeyEvent(LogicalKeyboardKey.arrowRight);
    await tester.pump();
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pump();
    expect(result.inputs.last.hasAnswer, isFalse);

    await tester.sendKeyEvent(LogicalKeyboardKey.arrowDown);
    await tester.pump();
    await tester.sendKeyEvent(LogicalKeyboardKey.space);
    await tester.pump();
    expect(result.inputs.last.captcha, {
      'Click': [
        [160.0, 100.0],
        [160.0, 110.0],
      ],
    });

    final data = tester
        .getSemantics(find.byKey(const Key('captcha_click_semantics')))
        .getSemanticsData();
    expect(data.label, '点击验证码图片');
    expect(data.value, contains('2/2'));
    expect(data.hint, contains('方向键'));
    expect(data.hasAction(SemanticsAction.tap), isTrue);

    await tester.sendKeyEvent(LogicalKeyboardKey.backspace);
    await tester.pump();
    expect(result.inputs.last.hasAnswer, isFalse);
    expect(find.byKey(const Key('captcha_click_reticle')), findsOneWidget);
    semantics.dispose();
  });

  testWidgets('captcha fetch failure shows error and retry recovers',
      (tester) async {
    final result = await _pumpCaptcha(
      tester,
      info: _rotateInfo(),
      error: Exception('offline'),
      failures: 1,
    );
    expect(find.byKey(const Key('captcha_error')), findsOneWidget);
    expect(find.byKey(const Key('captcha_retry')), findsOneWidget);
    expect(find.byKey(const Key('captcha_answer')), findsNothing);
    expect(result.inputs.last.enabled, isFalse);
    expect(result.repo.fetchCalls, 1);

    await tester.tap(find.byKey(const Key('captcha_retry')));
    await tester.pumpAndSettle();

    expect(result.repo.fetchCalls, 2);
    expect(find.byKey(const Key('captcha_error')), findsNothing);
    expect(find.byKey(const Key('captcha_answer')), findsOneWidget);
    expect(find.byKey(const Key('captcha_rotate_image')), findsOneWidget);
  });

  testWidgets('refresh loads a new captcha and clears the previous answer',
      (tester) async {
    final result = await _pumpCaptcha(tester, info: _sliderInfo());
    await tester.drag(
      find.byKey(const Key('captcha_slider_piece')),
      const Offset(60, 0),
    );
    await tester.pumpAndSettle();
    expect(result.inputs.last.hasAnswer, isTrue);

    result.repo.info = CaptchaInfo(
      enabled: true,
      captchaId: 'slider-2',
      type: 'slider',
      image: captchaPngDataUri(300, 200),
      extra: {
        'puzzle': captchaPngDataUri(50, 50),
        'puzzle_w': 50,
        'puzzle_h': 50,
      },
    );
    await tester.tap(find.byKey(const Key('captcha_refresh')));
    await tester.pumpAndSettle();

    expect(result.repo.fetchCalls, 2);
    expect(result.inputs.last.captchaId, 'slider-2');
    expect(result.inputs.last.hasAnswer, isFalse);
  });
}

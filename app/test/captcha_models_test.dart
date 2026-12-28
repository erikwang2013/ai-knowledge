import 'dart:ui' show Offset, Size;

import 'package:ai_knowledge/features/auth/captcha_models.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('toImagePoint scales display coordinates back to image pixels', () {
    expect(
      toImagePoint(30, 40, const Size(150, 100), const Size(300, 200)),
      [60.0, 80.0],
    );
    expect(
      toImagePoint(10, 20, Size.zero, const Size(300, 200)),
      [10.0, 20.0],
    );
  });

  test('rotateAnswer maps display rotation to original clockwise angle', () {
    expect(rotateAnswer(0), {'Rotate': 0.0});
    expect(rotateAnswer(90), {'Rotate': 270.0});
    expect(rotateAnswer(-30), {'Rotate': 30.0});
    expect(wrapDeg(190), -170.0);
  });

  test('toTrail converts samples and keeps first/last when thinning', () {
    final raw = [
      for (var i = 0; i < 205; i++) TrailSample(i.toDouble(), 0, i * 5.0),
    ];
    final trail = toTrail(
      raw,
      displaySize: const Size(150, 100),
      naturalSize: const Size(300, 200),
    );
    expect(trail.length, lessThanOrEqualTo(maxCaptchaTrailPoints + 1));
    expect(trail.first, [0.0, 0.0, 0.0]);
    expect(trail.last, [408.0, 0.0, 1020.0]);
  });

  test('sliderAnswerWithTrail uses integer duration_ms', () {
    final answer = sliderAnswerWithTrail(12.345, [
      [1.0, 2.0, 0.0],
      [3.0, 4.0, 120.6],
    ]);
    final payload = Map<String, dynamic>.from(
      (answer as Map)['SliderWithTrail'] as Map,
    );
    expect(payload['x'], 12.35);
    expect(payload['duration_ms'], 121);
    expect(payload['duration_ms'], isA<int>());
  });

  test('keyboardSliderAnswer synthesizes a 5-point trail of at least 600ms', () {
    final answer = keyboardSliderAnswer(10, 90, 0);
    final payload = Map<String, dynamic>.from(
      (answer as Map)['SliderWithTrail'] as Map,
    );
    expect(payload['x'], 90);
    expect(payload['duration_ms'], 600);
    final trail = payload['trail'] as List;
    expect(trail, hasLength(5));
    expect(trail.first, [10.0, 0.0, 0.0]);
    expect(trail.last, [90.0, 0.0, 600.0]);
  });

  test('clickAnswer requires the expected number of image-pixel points', () {
    const points = [Offset(60, 80), Offset(180, 120)];
    expect(clickAnswer(points.sublist(0, 1), 2), isNull);
    expect(clickAnswer(const [], 0), isNull);
    expect(clickAnswer(points, 2), {
      'Click': [
        [60.0, 80.0],
        [180.0, 120.0],
      ],
    });
  });
}

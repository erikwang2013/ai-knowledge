import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';

import '../features/auth/login_page.dart';
import '../features/auth/register_page.dart';
import '../features/home/home_page.dart';
import '../features/kb/doc_detail_page.dart';
import '../features/kb/kb_create_page.dart';
import '../features/kb/kb_detail_page.dart';
import '../features/kb/kb_list_page.dart';
import '../features/kb/retrieval_test_page.dart';
import 'session.dart';

final routerProvider = Provider<GoRouter>((ref) {
  final session = ref.watch(sessionProvider);
  final router = GoRouter(
    initialLocation: '/',
    refreshListenable: session,
    redirect: (context, state) {
      final loggedIn = session.isAuthenticated;
      final location = state.matchedLocation;
      final atAuthPage = location == '/login' || location == '/register';
      if (!loggedIn && !atAuthPage) return '/login';
      if (loggedIn && atAuthPage) return '/';
      return null;
    },
    routes: [
      GoRoute(path: '/login', builder: (context, state) => const LoginPage()),
      GoRoute(
        path: '/register',
        builder: (context, state) => const RegisterPage(),
      ),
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
  ref.onDispose(router.dispose);
  return router;
});

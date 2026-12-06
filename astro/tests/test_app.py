"""Tests for the chart web app.  Run:  .venv/bin/python -m unittest -v tests.test_app"""
import os
import sys
import unittest

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))

import app as webapp  # noqa: E402


class TestChartApp(unittest.TestCase):
    def setUp(self):
        self.client = webapp.app.test_client()

    def test_page_and_api(self):
        self.assertEqual(self.client.get("/").status_code, 200)
        self.assertIn("Asia/Kolkata", self.client.get("/api/zones").get_json())
        r = self.client.post("/api/chart", json={"date": "2013-07-31", "time": "12:25",
                                                 "lat": 17.385, "lon": 78.4867, "zone": "Asia/Kolkata"})
        self.assertEqual(r.get_json()["ascendant"]["sign"], "Libra")

    def test_links_follow_the_mount_prefix(self):
        # Served under /chart in production: every app URL in the page must carry the prefix.
        html = self.client.get("/", base_url="http://localhost/chart").get_data(as_text=True)
        self.assertIn('"/chart/api/zones"', html)
        self.assertIn('"/chart/api/chart"', html)
        self.assertIn("/chart/static/cities.js", html)
        self.assertNotIn('fetch("/api', html)

    def test_bad_input(self):
        r = self.client.post("/api/chart", json={"date": "2013-02-30", "time": "12:25",
                                                 "lat": 1, "lon": 1, "zone": "Asia/Kolkata"})
        self.assertEqual(r.status_code, 400)


if __name__ == "__main__":
    unittest.main()

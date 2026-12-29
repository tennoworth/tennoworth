export default {
  async fetch(request, env) {
    const asked = new Request(request);
    asked.headers.delete('If-None-Match');
    const page = await env.ASSETS.fetch(asked);
    if (page.status !== 404) return page;
    const response = new Response(page.body, page);
    response.headers.set('Cache-Control', 'no-store');
    return response;
  },
};

import assert from 'node:assert/strict'
import { mkdtemp, readFile, rm, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import path from 'node:path'
import { after, before, test } from 'node:test'

import { pluginTs } from '@kubb/plugin-ts'
import { createKubb } from 'kubb'

import { adapterLaravelRust, pluginLaravelRust, toOpenApi } from '../dist/index.js'
import type { Manifest } from '../dist/index.js'

const manifest: Manifest = {
  version: 1,
  routes: [
    route('users.show', 'GET', '/users/{user}', [{ name: 'user', optional: false, wildcard: false }]),
    route('users.update', 'PUT', '/users/{user}', [{ name: 'user', optional: false, wildcard: false }]),
    route('users.posts.index', 'GET', '/users/{user}/posts/{page?}', [
      { name: 'user', optional: false, wildcard: false },
      { name: 'page', optional: true, wildcard: false },
    ]),
    route('files.show', 'GET', '/files/{*path}', [{ name: 'path', optional: false, wildcard: true }]),
    route('posts.delete', 'DELETE', '/posts/{post}', [{ name: 'post', optional: false, wildcard: false }]),
    route('blog.show', 'GET', '/blog/{post:slug}', [{ name: 'post', optional: false, wildcard: false, key: 'slug' }]),
    {
      ...route('teams.show', 'GET', '/teams/{team}', [
        { name: 'account', optional: false, wildcard: false },
        { name: 'team', optional: false, wildcard: false },
      ]),
      domain: '{account}.example.com',
    },
  ],
  events: { OrderShipped: 'OrderShipped', 'order.cancelled': 'OrderCancelled' },
  channels: [
    { pattern: 'example-channel', kind: 'private', parameters: [] },
    { pattern: 'orders.{order}', kind: 'private', parameters: ['order'] },
    { pattern: 'users.{user}.notifications', kind: 'private', parameters: ['user'] },
    { pattern: 'rooms.{room}', kind: 'presence', parameters: ['room'] },
  ],
  pages: { 'users/Show': 'UserProps' },
  shared: 'SharedProps',
  schemas: {
    UserProps: { type: 'object', properties: { user: { $ref: '#/$defs/User' } }, required: ['user'] },
    User: { type: 'object', properties: { id: { type: 'integer', format: 'uint64' } }, required: ['id'] },
    SharedProps: { type: 'object', properties: { name: { type: 'string' } }, required: ['name'] },
    PostStatus: { type: 'string', enum: ['draft', 'in_review', 'published'] },
    Priority: { oneOf: [{ const: 'low', description: 'Whenever.' }, { const: 'high' }] },
    OrderShipped: {
      type: 'object',
      properties: { order_id: { type: 'integer' }, status: { $ref: '#/$defs/PostStatus' } },
      required: ['order_id', 'status'],
    },
    OrderCancelled: { type: 'object', properties: {}, required: [] },
  },
}

function route(name: string, method: string, uri: string, parameters: Manifest['routes'][number]['parameters']) {
  return { name, handler: `app::http::handlers::${name.replaceAll('.', '::')}`, methods: [method], uri, domain: null, parameters }
}

let dir: string
// eslint-disable-next-line @typescript-eslint/no-explicit-any
let routes: any
// eslint-disable-next-line @typescript-eslint/no-explicit-any
let enums: any
// eslint-disable-next-line @typescript-eslint/no-explicit-any
let broadcast: any

before(async () => {
  dir = await mkdtemp(path.join(tmpdir(), 'typegen-'))
  const input = path.join(dir, 'manifest.json')
  await writeFile(input, JSON.stringify(manifest))

  const kubb = createKubb({
    root: dir,
    input,
    output: { path: path.join(dir, 'gen') },
    adapter: adapterLaravelRust(),
    plugins: [pluginTs(), pluginLaravelRust({ importExtension: '.ts' })],
  })
  await kubb.build()

  routes = await import(path.join(dir, 'gen/routes/index.ts'))
  enums = await import(path.join(dir, 'gen/enums.ts'))
  broadcast = await import(path.join(dir, 'gen/broadcast.ts'))
})

after(() => rm(dir, { recursive: true, force: true }))

test('it rewrites $defs refs and drops formats OpenAPI does not know', () => {
  const document = toOpenApi(manifest) as { components: { schemas: Record<string, any> } }

  assert.equal(document.components.schemas.UserProps.properties.user.$ref, '#/components/schemas/User')
  assert.equal(document.components.schemas.User.properties.id.format, undefined)
})

test('it builds urls and methods', () => {
  assert.deepEqual(routes.users.show({ user: 7 }), { url: '/users/7', method: 'get' })
  assert.deepEqual(routes.users.update({ user: 7 }), { url: '/users/7', method: 'put' })
  assert.equal(routes.users.show.url({ user: 7 }, { query: { tab: 'posts', tags: ['a', 'b'] } }), '/users/7?tab=posts&tags%5B%5D=a&tags%5B%5D=b')
})

test('it nests handler modules and fills optional and wildcard parameters', () => {
  assert.equal(routes.users.posts.index.url({ user: 1 }), '/users/1/posts')
  assert.equal(routes.users.posts.index.url({ user: 1, page: 2 }), '/users/1/posts/2')
  assert.equal(routes.files.show.url({ path: 'a b/c.txt' }), '/files/a%20b/c.txt')
  assert.throws(() => routes.users.show.url({} as never), /Missing route parameter `user`/)
})

test('it reads a model passed as a parameter by its route key', () => {
  assert.equal(routes.users.show.url({ user: { id: 7, name: 'Taylor' } }), '/users/7')
  assert.equal(routes.blog.show.url({ post: { id: 1, slug: 'hello-world' } }), '/blog/hello-world')
  assert.equal(routes.blog.show.url({ post: 'hello-world' }), '/blog/hello-world')
  assert.deepEqual(routes.blog.show.definition.keys, { post: 'slug' })
  assert.throws(() => routes.blog.show.url({ post: { id: 1 } } as never), /Route parameter `post` for `\/blog\/\{post:slug\}` has no `slug`/)
})

test('it puts the domain in front of the path', () => {
  assert.equal(routes.teams.show.url({ account: 'acme', team: 3 }), '//acme.example.com/teams/3')
  assert.equal(routes.teams.show.definition.domain, '{account}.example.com')
  assert.equal(routes.users.show.definition.domain, undefined)
})

test('it keeps domain parameters out of the OpenAPI path', () => {
  const document = toOpenApi(manifest) as { paths: Record<string, any> }

  assert.deepEqual(
    document.paths['/teams/{team}'].get.parameters.map((parameter: { name: string }) => parameter.name),
    ['team'],
  )
})

test('it writes a constant for each string enum', async () => {
  assert.deepEqual(enums.PostStatus, { Draft: 'draft', InReview: 'in_review', Published: 'published' })
  assert.deepEqual(enums.Priority, { Low: 'low', High: 'high' })

  const source = await readFile(path.join(dir, 'gen/enums.ts'), 'utf8')
  assert.match(source, /export type PostStatus = "draft" \| "in_review" \| "published"/)
})

test('it names broadcast events the way Echo listens for them', async () => {
  assert.deepEqual(broadcast.events, { OrderShipped: 'OrderShipped', order_cancelled: '.order.cancelled' })

  const source = await readFile(path.join(dir, 'gen/broadcast.ts'), 'utf8')
  assert.match(source, /"OrderShipped": OrderShipped/)
  assert.match(source, /"\.order\.cancelled": OrderCancelled/)
  assert.match(source, /interface Events extends BroadcastEvents \{\}/)
})

test('it builds channel names from their patterns', async () => {
  assert.equal(broadcast.channels['example-channel'], 'example-channel')
  assert.equal(broadcast.channels.orders(42), 'orders.42')
  assert.equal(broadcast.channels.users(7).notifications, 'users.7.notifications')
  assert.equal(broadcast.channels.rooms('lobby'), 'rooms.lobby')

  const source = await readFile(path.join(dir, 'gen/broadcast.ts'), 'utf8')
  assert.match(source, /\| `orders\.\$\{string \| number\}`/)
})

test('it renames handlers JavaScript reserves', () => {
  assert.deepEqual(routes.posts.delete_({ post: 3 }), { url: '/posts/3', method: 'delete' })
})

test('it maps pages to the types plugin-ts generates', async () => {
  const pages = await readFile(path.join(dir, 'gen/pages.ts'), 'utf8')

  assert.match(pages, /import type \{ UserProps \} from '\.\/types\/UserProps\.ts'/)
  assert.match(pages, /"users\/Show": UserProps/)
  assert.match(pages, /import type \{ SharedProps as SharedPropsSchema \}/)
})

test('it writes to configured paths and names routes with a custom namer', async () => {
  const custom = await mkdtemp(path.join(tmpdir(), 'typegen-custom-'))
  const input = path.join(custom, 'manifest.json')
  await writeFile(input, JSON.stringify(manifest))

  await createKubb({
    root: custom,
    input,
    output: { path: path.join(custom, 'gen') },
    adapter: adapterLaravelRust(),
    plugins: [
      pluginTs(),
      pluginLaravelRust({
        output: { path: 'app' },
        routes: { path: 'api', name: (route) => ['actions', route.name.replaceAll('.', '_')] },
        pages: false,
        runtime: { path: 'lib/url.ts' },
        importExtension: '.ts',
        banner: '// custom\n',
      }),
    ],
  }).build()

  const actions = await readFile(path.join(custom, 'gen/app/api/actions.ts'), 'utf8')
  assert.match(actions, /^\/\/ custom\n/)
  assert.match(actions, /from '\.\.\/lib\/url\.ts'/)

  const generated = await import(path.join(custom, 'gen/app/api/index.ts'))
  assert.equal(generated.actions.users_posts_index.url({ user: 1 }), '/users/1/posts')
  await assert.rejects(readFile(path.join(custom, 'gen/app/pages.ts')))

  await rm(custom, { recursive: true, force: true })
})

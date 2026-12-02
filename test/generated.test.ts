// Checks the TypeScript `cargo test --test generate` writes to test/generated. `tsc -p test` type
// checks this file and the generated one strictly before Node runs it.
import assert from 'node:assert/strict'
import { test } from 'node:test'

import { channels, events, type BroadcastChannel, type BroadcastEvents } from './generated/broadcast.ts'
import { PostStatus, Priority } from './generated/enums.ts'
import type { PageName, PageProps, SharedProps } from './generated/pages.ts'
import { blog, files, posts, root, teams, users } from './generated/routes/index.ts'

test('it builds urls and methods', () => {
  assert.deepEqual(users.show({ user: 7 }), { url: '/users/7', method: 'get' })
  assert.deepEqual(users.update({ user: 7 }), { url: '/users/7', method: 'put' })
  assert.deepEqual(users.update.put({ user: 7 }), { url: '/users/7', method: 'put' })
  assert.deepEqual(root.home(), { url: '/', method: 'get' })
  assert.equal(
    users.show.url({ user: 7 }, { query: { tab: 'posts', tags: ['a', 'b'], active: true } }),
    '/users/7?tab=posts&tags%5B%5D=a&tags%5B%5D=b&active=1',
  )
})

test('it nests handler modules and fills optional and wildcard parameters', () => {
  assert.equal(users.posts.index.url({ user: 1 }), '/users/1/posts')
  assert.equal(users.posts.index.url({ user: 1, page: 2 }), '/users/1/posts/2')
  assert.equal(files.show.url({ path: 'a b/c.txt' }), '/files/a%20b/c.txt')
  assert.throws(() => users.show.url({} as never), /Missing route parameter `user`/)
})

test('it renames handlers JavaScript reserves', () => {
  assert.deepEqual(posts.delete_({ post: 3 }), { url: '/posts/3', method: 'delete' })
})

test('it reads a model passed as a parameter by its route key', () => {
  assert.equal(users.show.url({ user: { id: 7, name: 'Taylor' } }), '/users/7')
  assert.equal(blog.show.url({ post: { id: 1, slug: 'hello-world' } }), '/blog/hello-world')
  assert.equal(blog.show.url({ post: 'hello-world' }), '/blog/hello-world')
  assert.deepEqual(blog.show.definition.keys, { post: 'slug' })
  assert.throws(
    // @ts-expect-error a post is found by its slug, which this one lacks
    () => blog.show.url({ post: { id: 1 } }),
    /Route parameter `post` for `\/blog\/\{post:slug\}` has no `slug`/,
  )
})

test('it puts the domain in front of the path', () => {
  assert.equal(teams.show.url({ account: 'acme', team: 3 }), '//acme.example.com/teams/3')
  assert.equal(teams.show.definition.domain, '{account}.example.com')
})

test('it writes a constant for each string enum', () => {
  assert.deepEqual(PostStatus, { Draft: 'draft', InReview: 'in_review', Published: 'published' })
  assert.deepEqual(Priority, { Low: 'low', High: 'high' })

  const status: PostStatus = PostStatus.InReview
  assert.equal(status, 'in_review')
})

test('it maps pages to their props', () => {
  const page: PageName = 'users/Show'
  const props: PageProps<'users/Show'> = { user: { id: 1, email: null, status: 'draft' } }
  const shared: SharedProps = { name: 'Laravel' }

  assert.equal(page, 'users/Show')
  assert.equal(props.user.email, null)
  assert.equal(shared.name, 'Laravel')
})

test('it names broadcast events the way Echo listens for them', () => {
  assert.deepEqual(events, { OrderShipped: 'OrderShipped', order_cancelled: '.order.cancelled' })

  const payload: BroadcastEvents[typeof events.OrderShipped] = { order_id: 1, status: 'published' }
  const echo: Events['.order.cancelled'] = {}
  assert.equal(payload.order_id, 1)
  assert.deepEqual(echo, {})
})

test('it builds channel names from their patterns', () => {
  const names: Array<BroadcastChannel> = [
    channels['example-channel'],
    channels.orders(42),
    channels.users(7).notifications,
    channels.rooms('lobby'),
  ]

  assert.deepEqual(names, ['example-channel', 'orders.42', 'users.7.notifications', 'rooms.lobby'])
})

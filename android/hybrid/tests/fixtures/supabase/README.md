# Use Supabase from Android

Copy this directory into a new app. The example creates an anonymous user on
first launch and keeps that user's notes and photos. [The module](modules/supabase/)
owns the credentials, the HTTPS origin, the `notes` table, the `photos` bucket
and the names of two Edge Functions. The app holds only a login identifier.

| Call | What it does |
| --- | --- |
| `listNotes` | Reads the newest 100 notes. |
| `pushNotes` | Inserts up to 100 notes in one request. The server assigns their IDs. |
| `updateNote`, `removeNote` | Changes or deletes one note. Returns `false` if this user has no such note. |
| `saveNotes` | Inserts up to 100 notes with the IDs you give, and replaces those that exist. |
| `choosePhoto` | Opens the system photo picker. Returns a name for the photo, or an empty string if the person closed the picker. |
| `uploadPhoto` | Uploads the photo of that name. |
| `listPhotos`, `removePhoto` | Lists the newest 100 photos, or removes one. |
| `summarizeNotes`, `describePhoto` | Calls an Edge Function and returns its text. |

A note body has 1 to 2,048 UTF-16 units. A photo is a JPEG, PNG, WebP or
HEIC file of at most 10 MiB. [The screen](app.contract) calls the module
directly, except for **Send two notes**, which runs
[a TypeScript function](app.ts).

## Use a test project

1. Enable [anonymous sign-ins](https://supabase.com/docs/guides/auth/auth-anonymous).
   Review policies for the `authenticated` role, which includes anonymous users.
   This example has no CAPTCHA support.
2. Use a fresh project with the Data API enabled. Create the table, the
   [private bucket](https://supabase.com/docs/guides/storage/buckets/fundamentals) and their
   [row security policies](https://supabase.com/docs/guides/database/postgres/row-level-security)
   below. The server assigns the author. Each user's photos are in a folder
   named after the user.
3. [Deploy the two functions](#deploy-the-functions), or remove their calls.
4. In [Provider.kt](modules/supabase/android/Provider.kt), replace `PROJECT`
   with the project reference from `https://<ref>.supabase.co` and
   `PUBLISHABLE_KEY` with the [publishable key](https://supabase.com/docs/guides/getting-started/api-keys).
   Only use a key starting with `sb_publishable_`. Anyone can read it in the APK.

```sql
create table public.notes (
  id uuid primary key default gen_random_uuid(),
  author uuid not null default auth.uid(),
  created timestamptz not null default now(),
  body text not null
);
alter table public.notes enable row level security;
grant select, insert, update, delete on public.notes to authenticated;
create policy "own notes" on public.notes for all to authenticated
  using (author = (select auth.uid()))
  with check (author = (select auth.uid()));

insert into storage.buckets (id, name, public, file_size_limit, allowed_mime_types)
values ('photos', 'photos', false, 10485760,
  array['image/jpeg', 'image/png', 'image/webp', 'image/heic']);
create policy "own photos" on storage.objects for all to authenticated
  using (bucket_id = 'photos' and (storage.foldername(name))[1] = (select auth.uid()::text))
  with check (bucket_id = 'photos' and (storage.foldername(name))[1] = (select auth.uid()::text));
```

With the [Android build tools](https://exact.expo.dev/docs/platforms/android)
installed, run `exact check android` and `exact build android`
from this directory. Install the APK and send a batch. Close and reopen
the app, send another batch and check that all four rows have the same
author. Sign out and reopen. The app should stay signed out. A new guest
session creates a different user. **Signing out loses access to the
anonymous account.**

`exact check` refuses `local/supabase` for every other platform until you add
a provider for it.

### Deploy the functions

Each [function](https://supabase.com/docs/guides/functions) receives a JSON
object and answers `{"text": "…"}` within 60 seconds. `describe-photo` gets
the photo's place in the bucket as `path`. `summarize-notes` gets an empty
object. Forward the caller's two headers so that the policies above apply to
what the function reads:

```ts
Deno.serve(async (request) => {
  const headers = new Headers();
  for (const name of ["apikey", "authorization"]) {
    headers.set(name, request.headers.get(name) ?? "");
  }
  const url = `${Deno.env.get("SUPABASE_URL")}/rest/v1/notes?select=body`;
  const notes = await fetch(url, { headers });
  if (!notes.ok) return new Response(null, { status: 502 });
  return Response.json({ text: `${(await notes.json()).length} notes` });
});
```

## Retry a request

The module sends each request once. If the reply is lost, the server may
still have done the work.

- Sending `saveNotes`, `updateNote`, `uploadPhoto`, `removeNote` or
  `removePhoto` again is safe. A repeated removal returns `false`.
- Repeating `pushNotes` can duplicate rows, so check the table first. To make
  an insert safe to repeat, give each note a lowercase UUID and use `saveNotes`.
- A photo is named after its content. `choosePhoto` keeps a copy in the app's
  cache until its upload succeeds or the user signs out, so a failed upload
  can be repeated without another visit to the picker. If Android has cleared
  the cache, choose the photo again.

The module runs one request at a time, so signing out waits for an upload
in progress.

## How the session survives a restart

- `openSession(createAfterSignOut=false)` restores a random login identifier.
  A missing file starts the first login. A signed-out record returns an empty
  string until the user chooses to start again. An unreadable record fails.
  **Reopen** retries the read. If a new signup fails after sign-out,
  **Start a new guest session** retries that signup.
- Every other call checks the login under a lock shared across launches. A token
  with at most 60 seconds left triggers one [refresh](https://supabase.com/docs/guides/auth/sessions).
  The module checks the user and saves both tokens before it sends the request.
- `signOut` saves the signed-out record first. It refreshes once if the token
  has at most 60 seconds left, then asks Supabase to [revoke this session](https://supabase.com/docs/guides/auth/signout).
  If either request fails, the app shows **Signed out locally**. The server
  session may still be active. Old calls cannot write or sign out a later login.

Android keeps the encryption key in the [Keystore](https://developer.android.com/privacy-and-security/keystore)
and the encrypted record in [noBackupFilesDir](https://developer.android.com/identity/data/autobackup).
`exact test` supplies replies to the app. The [JVM test](../../jvm/SupabaseTest.kt)
runs the module against test keys and a stand-in for the project. The Keystore,
the photo picker and live requests need a separate test on Android.

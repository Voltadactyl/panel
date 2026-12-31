# Running the panel

## First-time setup

The first time you open the panel, it guides you through setup:

1. **Your account.** It's the first one, so it becomes the admin.
2. **Email.** Enter your mail server's SMTP details, or skip this and add them later in the admin panel.
3. **Confirm.** Enter the code the panel emails you, which also checks that the mail server works.
4. **Who can join.** Only people you add, or anyone who signs up and confirms their email.

Do this right after deploying, because until then anyone who opens the panel can.

## Updates

Under **Admin**, **Updates**, the panel looks for new releases on GitHub and can replace itself with one. It copies its database first. If the new version doesn't start, the old one comes back with its data. Your services keep running all the time.

The copy of the database is called `before_update_` and its name, and stays until the next update.

## The secret key

The panel encrypts the passwords and keys it saves, such as those of services, S3 buckets and the mail server. It makes the key for that by itself and keeps it in `/data/secret.key`, in the volume `panel`. **Keep a copy of that file.** A backup of the database can't be used without it, and the panel doesn't start if it's gone. To choose the key yourself, set `VOLTADACTYL_SECRET_KEY` to at least 32 random characters before the first deploy.

## Passwords and two-factor login

Turn on two-factor login under **Settings**, **Security** to also need a code from an authenticator app, on the panel and for SFTP. Do this at least for admin accounts.

People who forget their password can get a code by email. An admin can also make one, or turn off someone's two-factor login, with **Login help** under **Admin**. If no admin can log in anymore, run this in the panel's container. It shows a new password and turns off two-factor login for that account.

```bash
voltadactyl reset-password USERNAME
```

## Activity

Admins can see who did what in the last 90 days under **Admin**, **Activity**, including what the panel did by itself, such as deploying a new commit. Each service also has its own **Activity** page.

## Name, logo and captcha

Under **Admin** you can give the panel your own name and logo, and protect login and sign-up with Cloudflare Turnstile, hCaptcha or Google reCAPTCHA v2. If the captcha ever stops working and keeps you out, set `VOLTADACTYL_CAPTCHA=off` in the panel's environment and deploy it again.

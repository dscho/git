#!/usr/bin/perl
use strict;
use warnings;
use bytes;
use Cwd qw(abs_path);
use File::Path qw(make_path);

die "Usage: $0 [log-directory [findutils-bin-directory]]\n" if @ARGV > 2;
my $logdir = $ARGV[0] // 'findutils-environment';
my $bindir = abs_path($ARGV[1] // '/usr/bin');
my $systemroot = $ENV{SYSTEMROOT} // $ENV{SystemRoot}
	or die "SYSTEMROOT is not set\n";
my $msystem = $ENV{MSYSTEM} // die "MSYSTEM is not set\n";
my $path = $ENV{PATH} // die "PATH is not set\n";
my $cmd = "$systemroot\\System32\\cmd.exe";
my $timeout = '/usr/bin/timeout.exe';
my $cargo = 'CARGO_REGISTRIES_GITCLIENT_DEPENDENCIES_TOKEN';
my $system = 'SYSTEM_ACCESSTOKEN';
make_path("$logdir/probe-directory");
$logdir = abs_path($logdir);
open my $input, '>', "$logdir/input" or die "$logdir/input: $!\n";
print {$input} "probe\0";
close $input or die "close input: $!\n";
chdir "$logdir/probe-directory" or die "chdir: $!\n";
$| = 1;
print "Reproducer MSYSTEM=$msystem; PATH value bytes=", length($path), "\n";

my $probe = <<'PERL';
use bytes;
my $size = 0;
$size += length($_) + length($ENV{$_}) + 2 for keys %ENV;
printf "MSYS probe: %d entries, %d bytes, %s\n",
	scalar(keys %ENV), $size, join(",", @ARGV);
PERL

sub environment_size {
	my ($env) = @_;
	my $size = 0;
	$size += length($_) + length($env->{$_}) + 2 for keys %$env;
	return $size;
}

sub synthetic_environment {
	my ($total, $count, $cargo_size, $system_size) = @_;
	my %env = (PATH => $path, SYSTEMROOT => $systemroot,
		WINDIR => $systemroot, MSYSTEM => $msystem,
		LC_ALL => 'C', MSYS2_ARG_CONV_EXCL => '*');
	$env{$cargo} = 'x' x $cargo_size if $cargo_size;
	$env{$system} = 'x' x $system_size if $system_size;
	my @padding = map { sprintf 'PAD_%03d', $_ }
		1 .. ($count - scalar(keys %env));
	$env{$_} = '' for @padding;
	my $remaining = $total - environment_size(\%env);
	die "Environment target is too small\n" if $remaining < 0;
	for my $i (0 .. $#padding) {
		my $size = int($remaining / scalar(@padding));
		$size++ if $i < $remaining % scalar(@padding);
		$env{$padding[$i]} = 'x' x $size;
	}
	return %env;
}

my $failures = 0;
sub run {
	my ($name, $stdin, $expected, @command) = @_;
	my $log = "$logdir/$name.log";
	print "\n$name: @command\n";
	my $pid = fork();
	die "fork: $!\n" unless defined $pid;
	if (!$pid) {
		open STDIN, '<', $stdin or die "$stdin: $!\n";
		open STDOUT, '>', $log or die "$log: $!\n";
		open STDERR, '>&', \*STDOUT or die "redirect stderr: $!\n";
		exec {$timeout} $timeout, '--kill-after=5s', '30s', @command;
		die "exec timeout: $!\n";
	}
	waitpid($pid, 0) == $pid or die "waitpid: $!\n";
	my $status = $?;
	open my $output, '<', $log or die "$log: $!\n";
	my $text = do { local $/; <$output> } // '';
	close $output;
	print $text;
	$text =~ s/\r\n/\n/g;
	my $exit = $status == -1 ? 127 :
		$status & 127 ? 128 + ($status & 127) : $status >> 8;
	my $ok = !$exit && (!defined($expected) ||
		index($text, $expected) >= 0);
	print "$name: exit=$exit, ", $ok ? "PASS\n" : "FAIL\n";
	$failures++ unless $ok;
}

run('xargs-version', '/dev/null', undef, "$bindir/xargs.exe", '--version');
run('find-version', '/dev/null', undef, "$bindir/find.exe", '--version');
run('runtime-version', '/dev/null', undef, '/usr/bin/uname.exe', '-a');

# Values are synthetic padding; only totals and token lengths match the logs.
my @cases = (
	['baseline', 16384, 479, 0, 0],
	['line-max', 27904, 479, 0, 0],
	['below-line-max', 27905, 479, 0, 0],
	['headroom-limit', 29952, 479, 0, 0],
	['large', 40000, 479, 0, 0],
	['x64-signed', 31733, 479, 2667, 2660],
	['arm64-signed', 30637, 462, 2669, 2662],
);
for my $case (@cases) {
	my ($name, @sizes) = @$case;
	my %original = synthetic_environment(@sizes);
	my @variants = (['original']);
	push @variants, ['no-cargo', $cargo], ['no-system', $system],
		['neither-token', $cargo, $system] if $sizes[2];
	for my $variant (@variants) {
		my ($suffix, @remove) = @$variant;
		local %ENV = %original;
		delete @ENV{@remove};
		my $bytes = environment_size(\%ENV);
		my $entries = scalar(keys %ENV);
		my $label = "$name-$suffix";
		print "\n$label: $entries entries, $bytes bytes (synthetic)\n";
		run("$label-limits", '/dev/null', undef,
			"$bindir/xargs.exe", '--show-limits', '-r');
		for my $target ('msys', 'native') {
			my @child = $target eq 'msys' ? ($^X, '-e', $probe) :
				($cmd, '/d', '/c', 'echo', 'NATIVE_PROBE');
			my $marker = $target eq 'msys' ?
				"MSYS probe: $entries entries, $bytes bytes, " :
				'NATIVE_PROBE ';
			run("$label-direct-$target", '/dev/null',
				"${marker}probe", @child, 'probe');
			run("$label-xargs-$target", "$logdir/input",
				"${marker}probe", "$bindir/xargs.exe",
				'-0', @child);
			for my $terminator (';', '+') {
				my $kind =
					$terminator eq ';' ? 'single' : 'batch';
				run("$label-find-$kind-$target", '/dev/null',
					"$marker.", "$bindir/find.exe",
					'.', '-maxdepth', '0', '-exec', @child,
					'{}', $terminator);
			}
		}
		die "Small-environment baseline failed; check the probe logs\n"
			if $name eq 'baseline' && $failures;
	}
}
print "\nFailed probes: $failures\n";
exit($failures ? 1 : 0);
